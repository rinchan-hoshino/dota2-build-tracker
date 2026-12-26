//! Pure Rust RPG data fetcher & icon atlas baker (`fetch-rpg-data`, `build-rpg-icons`).
//! Sources (100% public read-only, zero Cloudflare bypass, zero Python):
//! 1. `SteamDatabase/GameTracking-Dota2` (Valve official Dark Carnival Act II data files)
//! 2. `umidsodikov/midway-of-madness-plus` (MIT License, Copyright (c) 2026 Umid Sodikov)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fulcrum::core::atlas::{encode_atlas, PortraitAtlas};
use fulcrum::core::model::MetaMatrix;
use fulcrum::core::rpg::catalog::{
    AffixDef, ArchetypePlan, ArchetypeProfile, BuildSlotRole, BuildSlotSpec, ConsumablePriority,
    RpgCatalog, RpgHeroEntry, RpgItemDef, SouvenirDef, RPG_CATALOG_SCHEMA_VERSION,
    SURVIVAL_ITEM_POOL,
};
use fulcrum::core::rpg::copy_lint::lint_catalog;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use serde_json::Value;

use crate::rpg_zh::{
    ability_icon_names_for_hero, ability_zh_names_for_hero, classify_affix_short_tag,
    classify_archetype_profile, classify_souvenir_short_tag, format_affix_zh_name, lookup_hero_zh,
    lookup_item_zh, sanitize_short_tag, sanitize_visible_name, RPG_HEROES_ZH,
};

const GAMETRACKING_BASE: &str =
    "https://raw.githubusercontent.com/SteamDatabase/GameTracking-Dota2/master";
const MIDWAY_PLUS_BASE: &str =
    "https://raw.githubusercontent.com/umidsodikov/midway-of-madness-plus/main/data";
const HIGHESTOP_TREE_API: &str =
    "https://api.github.com/repos/highestop/dota2-midway-of-madness/git/trees/main?recursive=1";
const HIGHESTOP_RAW_BASE: &str =
    "https://cdn.jsdelivr.net/gh/highestop/dota2-midway-of-madness@main";

pub fn cmd_fetch_rpg_data(root: &Path, args: &[String]) -> Result<(), String> {
    let mut from_cache: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--from-cache" {
            if let Some(p) = args.get(i + 1) {
                from_cache = Some(PathBuf::from(p));
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    let cache_dir = from_cache
        .clone()
        .unwrap_or_else(|| root.join("target").join("rpg_cache"));
    fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(25))
        .user_agent("Fulcrum/0.1.0")
        .build();

    let offline_only = from_cache.is_some();

    // 1. Fetch SteamDatabase/GameTracking-Dota2 official hero list & optional VDF item recipes
    let herolist_txt = fetch_cached_text(
        &agent,
        &format!("{GAMETRACKING_BASE}/game/dota_addons/dark_carnival/scripts/npc/herolist.txt"),
        &cache_dir.join("herolist.txt"),
        offline_only,
    )?;
    let official_hero_npcs = parse_herolist_vdf(&herolist_txt);
    println!("Parsed {} official Dark Carnival heroes from GameTracking-Dota2", official_hero_npcs.len());

    // Best-effort Valve VDF ItemRequirements supplement (npc_items_custom.txt + items.txt)
    let mut vdf_recipes: HashMap<String, Vec<String>> = HashMap::new();
    for (rel_path, cache_name) in [
        ("game/dota_addons/dark_carnival/scripts/npc/npc_items_custom.txt", "npc_items_custom.txt"),
        ("game/dota/pak01_dir/scripts/npc/items.txt", "items_vdf.txt"),
    ] {
        if let Ok(txt) = fetch_cached_text(
            &agent,
            &format!("{GAMETRACKING_BASE}/{rel_path}"),
            &cache_dir.join(cache_name),
            offline_only,
        ) {
            for (k, v) in parse_item_requirements_vdf(&txt) {
                vdf_recipes.entry(k).or_insert(v);
            }
        }
    }
    if !vdf_recipes.is_empty() {
        println!("Parsed {} VDF ItemRequirements recipes from GameTracking-Dota2", vdf_recipes.len());
    }

    // 2. Fetch MIT statistical & localization datasets from umidsodikov/midway-of-madness-plus
    let winrates_v: Value = fetch_cached_json(
        &agent,
        &format!("{MIDWAY_PLUS_BASE}/winrates.json"),
        &cache_dir.join("winrates.json"),
        offline_only,
    )?;
    let item_winrates_v: Value = fetch_cached_json(
        &agent,
        &format!("{MIDWAY_PLUS_BASE}/item_winrates.json"),
        &cache_dir.join("item_winrates.json"),
        offline_only,
    )?;
    let run_stats_v: Value = fetch_cached_json(
        &agent,
        &format!("{MIDWAY_PLUS_BASE}/run_stats.json"),
        &cache_dir.join("run_stats.json"),
        offline_only,
    )?;
    let items_v: Value = fetch_cached_json(
        &agent,
        &format!("{MIDWAY_PLUS_BASE}/items.json"),
        &cache_dir.join("items.json"),
        offline_only,
    )?;
    let souvenirs_v: Value = fetch_cached_json(
        &agent,
        &format!("{MIDWAY_PLUS_BASE}/souvenirs.json"),
        &cache_dir.join("souvenirs.json"),
        offline_only,
    )?;
    let affixes_v: Value = fetch_cached_json(
        &agent,
        &format!("{MIDWAY_PLUS_BASE}/affixes.json"),
        &cache_dir.join("affixes.json"),
        offline_only,
    )?;

    // Build NPC -> Dota hero_id lookup from existing meta_matrix.json + winrates.json
    let mut npc_to_id: HashMap<String, u16> = HashMap::new();
    let meta_path = root.join("assets").join("meta_matrix.json");
    if let Ok(bytes) = fs::read(&meta_path) {
        if let Ok(matrix) = serde_json::from_slice::<MetaMatrix>(&bytes) {
            for h in matrix.heroes {
                npc_to_id.insert(h.npc.to_ascii_lowercase(), h.id);
            }
        }
    }
    if let Some(heroes_obj) = winrates_v.get("heroes").and_then(|v| v.as_object()) {
        for (npc, hval) in heroes_obj {
            if let Some(id) = hval.get("dota_hero_id").and_then(|v| v.as_u64()) {
                if id > 0 {
                    npc_to_id.insert(npc.to_ascii_lowercase(), id as u16);
                }
            }
        }
    }

    // Parse item winrates map for scoring
    let mut item_wr_map: HashMap<String, f32> = HashMap::new();
    if let Some(obj) = item_winrates_v.get("items").and_then(|v| v.as_object()) {
        for (iid, v) in obj {
            if let Some(wr) = v.get("winrate").and_then(|x| x.as_f64()) {
                item_wr_map.insert(iid.clone(), (wr / 100.0).clamp(0.05, 0.99) as f32);
            }
        }
    }

    // 3. Build RpgItemDef list from items.json (preserving antiques, costs, recipes, Chinese names)
    let mut next_icon_id: u16 = 1;
    let mut items_map: BTreeMap<String, RpgItemDef> = BTreeMap::new();
    if let Some(arr) = items_v.as_array() {
        for row in arr {
            let Some(item_id) = row.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            if item_id.is_empty() || item_id.starts_with("item_recipe_") {
                continue;
            }
            let category = row.get("category").and_then(|v| v.as_str()).unwrap_or("");
            let shop_group = row.get("shop_group").and_then(|v| v.as_str()).unwrap_or("");
            let is_antique = category.eq_ignore_ascii_case("antique")
                || shop_group.eq_ignore_ascii_case("antique")
                || shop_group.eq_ignore_ascii_case("antiques")
                || item_id.contains("antique");

            let cost = row
                .get("cost")
                .and_then(|v| v.as_u64())
                .or_else(|| row.get("gold_cost").and_then(|v| v.as_u64()))
                .unwrap_or(if is_antique { 2200 } else { 1200 }) as u32;
            // Isolate non-purchasable 0-gold special entries from shop item catalog
            if cost == 0 {
                continue;
            }

            let mut components: Vec<String> = row
                .get("recipe")
                .and_then(|r| r.get("variants"))
                .and_then(|v| v.as_array())
                .and_then(|vs| vs.first())
                .and_then(|v0| v0.as_array())
                .or_else(|| {
                    row.get("components")
                        .or_else(|| row.get("recipe"))
                        .and_then(|v| v.as_array())
                })
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .filter(|s| !s.is_empty() && !s.starts_with("item_recipe_"))
                        .map(|s| s.to_string())
                        .collect()
                })
                .unwrap_or_default();
            if components.is_empty() {
                if let Some(vdf_comps) = vdf_recipes.get(item_id) {
                    components = vdf_comps.clone();
                }
            }

            let (zh_name, short_tag) = if let Some((zh, tag)) = lookup_item_zh(item_id) {
                (zh.to_string(), tag.to_string())
            } else {
                let raw_zh = row
                    .get("name_zh")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| row.get("name_en").and_then(|v| v.as_str()))
                    .unwrap_or(item_id);
                let zh = sanitize_visible_name(raw_zh, "模式装备");
                let tag = if is_antique {
                    "古董核心".to_string()
                } else if cost >= 4000 {
                    "核心大件".to_string()
                } else if cost >= 2000 {
                    "中期核心".to_string()
                } else {
                    "路线配件".to_string()
                };
                (zh, tag)
            };

            let icon_id = next_icon_id;
            next_icon_id = next_icon_id.saturating_add(1);
            items_map.insert(
                item_id.to_string(),
                RpgItemDef {
                    item_id: item_id.to_string(),
                    icon_id,
                    zh_name,
                    cost,
                    is_antique,
                    components,
                    short_tag: sanitize_short_tag(&short_tag, "核心配件"),
                },
            );
        }
    }

    // Ensure every curated archetype target item exists in items_map (and inherits VDF recipe if known)
    for hm in RPG_HEROES_ZH {
        for &tid in hm.arch1_targets.iter().chain(hm.arch2_targets.iter()) {
            if !items_map.contains_key(tid) {
                let (zh, tag) = lookup_item_zh(tid).unwrap_or(("核心装备", "核心增伤"));
                let icon_id = next_icon_id;
                next_icon_id = next_icon_id.saturating_add(1);
                let components = vdf_recipes.get(tid).cloned().unwrap_or_default();
                items_map.insert(
                    tid.to_string(),
                    RpgItemDef {
                        item_id: tid.to_string(),
                        icon_id,
                        zh_name: zh.to_string(),
                        cost: 4200,
                        is_antique: false,
                        components,
                        short_tag: tag.to_string(),
                    },
                );
            }
        }
    }

    // Ensure every component referenced by any item recipe exists in items_map so recipe trees resolve cleanly
    let mut missing_comp_ids: Vec<String> = Vec::new();
    for item in items_map.values() {
        for comp in &item.components {
            if !items_map.contains_key(comp) && !missing_comp_ids.contains(comp) {
                missing_comp_ids.push(comp.clone());
            }
        }
    }
    for cid in missing_comp_ids {
        let (zh, tag) = lookup_item_zh(&cid).unwrap_or(("基础配件", "路线配件"));
        let icon_id = next_icon_id;
        next_icon_id = next_icon_id.saturating_add(1);
        items_map.insert(
            cid.clone(),
            RpgItemDef {
                item_id: cid,
                icon_id,
                zh_name: zh.to_string(),
                cost: 900,
                is_antique: false,
                components: vec![],
                short_tag: tag.to_string(),
            },
        );
    }

    // Enforce closed-loop recipe cost invariant: for every composite item, `item.cost >= sum(direct_component.cost)`
    // (fixes upstream patch drift such as Heart of Tarrasque 4200 vs 4500 component sum).
    let comp_cost_snapshot: HashMap<String, u32> = items_map
        .iter()
        .map(|(k, v)| (k.clone(), v.cost))
        .collect();
    for item in items_map.values_mut() {
        if !item.components.is_empty() {
            let direct_sum: u32 = item
                .components
                .iter()
                .map(|c| comp_cost_snapshot.get(c).copied().unwrap_or(0))
                .sum();
            if direct_sum > item.cost {
                item.cost = direct_sum;
            }
        }
    }

    // 4. Build Heroes & Archetypes (all 31 official Dark Carnival heroes)
    let mut hero_npcs: Vec<String> = if !official_hero_npcs.is_empty() {
        official_hero_npcs
    } else {
        RPG_HEROES_ZH.iter().map(|h| h.npc.to_string()).collect()
    };
    // Deduplicate while preserving order
    let mut seen_npcs = HashSet::new();
    hero_npcs.retain(|n| seen_npcs.insert(n.clone()));

    let mut heroes_out: Vec<RpgHeroEntry> = Vec::with_capacity(hero_npcs.len());
    let mut archetypes_out: Vec<ArchetypePlan> = Vec::with_capacity(hero_npcs.len() * 2);
    let mut hero_primary_arch: HashMap<u16, String> = HashMap::new();

    for npc in &hero_npcs {
        let meta = lookup_hero_zh(npc);
        let hero_id = npc_to_id
            .get(npc)
            .copied()
            .or_else(|| meta.map(|m| m.fallback_id))
            .unwrap_or(0);
        if hero_id == 0 {
            continue;
        }

        // Extract real winrate & game count from winrates.json
        let (d5_winrate, d5_games) = winrates_v
            .pointer(&format!("/heroes/{npc}"))
            .map(|hv| {
                let g = hv.get("games").and_then(|v| v.as_u64()).unwrap_or(500) as u32;
                let wr_pct = hv.get("winrate").and_then(|v| v.as_f64()).unwrap_or(45.0);
                let wr = if wr_pct > 1.0 { wr_pct / 100.0 } else { wr_pct };
                (wr.clamp(0.10, 0.90) as f32, g)
            })
            .unwrap_or((0.46, 500));

        // Extract top winning items from run_stats.json for this hero
        let mut top_run_items: Vec<(String, f32)> = Vec::new();
        if let Some(hero_items) = run_stats_v
            .pointer(&format!("/heroes/{npc}/items"))
            .and_then(|v| v.as_object())
        {
            for (iid, arr) in hero_items {
                if let Some(a) = arr.as_array() {
                    if a.len() >= 2 {
                        let g = a[0].as_f64().unwrap_or(0.0);
                        let w = a[1].as_f64().unwrap_or(0.0);
                        if g >= 40.0 && items_map.contains_key(iid) {
                            let wr = ((w + 15.0) / (g + 30.0)) as f32;
                            top_run_items.push((iid.clone(), wr));
                        }
                    }
                }
            }
        }
        top_run_items.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });

        let (zh_name, default_unlocked, aura_tags, role_dims, short_reason, archs) =
            if let Some(m) = meta {
                let mut t1: Vec<String> = m.arch1_targets.iter().map(|s| s.to_string()).collect();
                let mut t2: Vec<String> = m.arch2_targets.iter().map(|s| s.to_string()).collect();

                // Collect top winning antiques for this hero from run_stats
                let top_antiques: Vec<String> = top_run_items
                    .iter()
                    .filter(|(iid, _)| items_map.get(iid).map(|d| d.is_antique).unwrap_or(false))
                    .map(|(iid, _)| iid.clone())
                    .collect();

                // Role-appropriate fallback antiques when run_stats has < 2 distinct antiques
                let fallback_ant1 = if m.role_dims[0] >= 0.80 {
                    "item_dc_arcanists_armor"
                } else if m.role_dims[3] >= 0.85 {
                    "item_dc_spell_prism"
                } else {
                    "item_dc_penta_edged_sword"
                };
                let fallback_ant2 = if m.role_dims[0] >= 0.80 {
                    "item_dc_giants_ring"
                } else if m.role_dims[1] >= 0.85 {
                    "item_dc_timeless_relic"
                } else {
                    "item_dc_paladin_sword"
                };

                // Ensure BOTH primary (t1) and secondary (t2) archetypes prioritize >= 1 antique at index 0
                let ant1 = top_antiques
                    .first()
                    .cloned()
                    .unwrap_or_else(|| fallback_ant1.to_string());
                if items_map.contains_key(&ant1) && !t1.iter().any(|x| items_map.get(x).map(|d| d.is_antique).unwrap_or(false)) {
                    t1.insert(0, ant1.clone());
                }

                let ant2 = top_antiques
                    .iter()
                    .find(|a| *a != &ant1)
                    .cloned()
                    .or_else(|| top_antiques.first().cloned())
                    .unwrap_or_else(|| fallback_ant2.to_string());
                if items_map.contains_key(&ant2) && !t2.iter().any(|x| items_map.get(x).map(|d| d.is_antique).unwrap_or(false)) {
                    t2.insert(0, ant2.clone());
                }

                // Build complete 6-slot build chassis + consumables for both archetypes (Spec §3.2)
                let abil_names = ability_zh_names_for_hero(npc).map(|s| s.to_string());
                let prof1 = classify_archetype_profile(npc, m.arch1_id, m.arch1_targets, m.role_dims);
                let prof2 = classify_archetype_profile(npc, m.arch2_id, m.arch2_targets, m.role_dims);

                let (slots1, cons1) = build_six_slot_chassis(
                    m.arch1_id,
                    prof1,
                    &t1,
                    &ant1,
                    &top_run_items,
                    &items_map,
                );
                let (slots2, cons2) = build_six_slot_chassis(
                    m.arch2_id,
                    prof2,
                    &t2,
                    &ant2,
                    &top_run_items,
                    &items_map,
                );

                let target_items1 = ordered_targets_from_slots(&slots1);
                let target_items2 = ordered_targets_from_slots(&slots2);
                let key1: Vec<String> = target_items1.iter().skip(1).take(2).cloned().collect();
                let key2: Vec<String> = target_items2.iter().skip(1).take(2).cloned().collect();

                let a1 = ArchetypePlan {
                    id: m.arch1_id.to_string(),
                    hero_id,
                    zh_name: m.arch1_zh.to_string(),
                    short_desc: m.arch1_desc.to_string(),
                    d5_winrate: (d5_winrate + 0.03).clamp(0.15, 0.95),
                    core_souvenirs: Vec::new(),
                    key_items: key1,
                    build_slots: slots1,
                    consumables: cons1,
                    target_items: target_items1,
                    skill_order: m.arch1_skill_order.to_vec(),
                    skill_summary: m.arch1_skill_summary.to_string(),
                    ability_zh_names: abil_names.clone(),
                    ability_icon_ids: [0; 4],
                    profile: prof1,
                };
                let a2 = ArchetypePlan {
                    id: m.arch2_id.to_string(),
                    hero_id,
                    zh_name: m.arch2_zh.to_string(),
                    short_desc: m.arch2_desc.to_string(),
                    d5_winrate: d5_winrate.clamp(0.15, 0.95),
                    core_souvenirs: Vec::new(),
                    key_items: key2,
                    build_slots: slots2,
                    consumables: cons2,
                    target_items: target_items2,
                    skill_order: m.arch2_skill_order.to_vec(),
                    skill_summary: m.arch2_skill_summary.to_string(),
                    ability_zh_names: abil_names,
                    ability_icon_ids: [0; 4],
                    profile: prof2,
                };
                (
                    m.zh_name.to_string(),
                    m.default_unlocked,
                    m.aura_tags.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                    m.role_dims,
                    m.short_reason.to_string(),
                    vec![a1, a2],
                )
            } else {
                let aid = format!("hero_{hero_id}_main");
                let raw_targets: Vec<String> = top_run_items
                    .iter()
                    .take(4)
                    .map(|(iid, _)| iid.clone())
                    .collect();
                let ant = top_run_items
                    .iter()
                    .find(|(iid, _)| items_map.get(iid).map(|d| d.is_antique).unwrap_or(false))
                    .map(|(iid, _)| iid.clone())
                    .unwrap_or_else(|| "item_dc_penta_edged_sword".to_string());
                let (slots, cons) = build_six_slot_chassis(
                    &aid,
                    ArchetypeProfile::MeleePhysical,
                    &raw_targets,
                    &ant,
                    &top_run_items,
                    &items_map,
                );
                let target_items = ordered_targets_from_slots(&slots);
                let a1 = ArchetypePlan {
                    id: aid,
                    hero_id,
                    zh_name: "常规物理输出".to_string(),
                    short_desc: "稳健通关".to_string(),
                    d5_winrate,
                    core_souvenirs: Vec::new(),
                    key_items: target_items.iter().skip(1).take(2).cloned().collect(),
                    build_slots: slots,
                    consumables: cons,
                    target_items,
                    skill_order: vec![0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
                    skill_summary: "优先 Q · 次选 W · 终极技能优先".to_string(),
                    ability_zh_names: ability_zh_names_for_hero(npc).map(|s| s.to_string()),
                    ability_icon_ids: [0; 4],
                    profile: ArchetypeProfile::MeleePhysical,
                };
                (
                    sanitize_visible_name(npc.strip_prefix("npc_dota_hero_").unwrap_or(npc), "迷乱奇境英雄"),
                    false,
                    vec!["增伤".to_string()],
                    [0.5, 0.7, 0.7, 0.5],
                    "木偶王难度推荐".to_string(),
                    vec![a1],
                )
            };

        let arch_ids: Vec<String> = archs.iter().map(|a| a.id.clone()).collect();
        if let Some(first_aid) = arch_ids.first() {
            hero_primary_arch.insert(hero_id, first_aid.clone());
        }
        archetypes_out.extend(archs);

        heroes_out.push(RpgHeroEntry {
            hero_id,
            npc_name: npc.clone(),
            zh_name,
            default_unlocked,
            d5_winrate,
            d5_games,
            aura_tags,
            role_dims,
            short_reason: sanitize_short_tag(&short_reason, "木偶王推荐"),
            archetype_ids: arch_ids,
            ability_icon_ids: [0; 4],
        });
    }

    // 5. Parse Souvenirs from souvenirs.json (real effect-based short_tag + heroes_core/heroes_flex weights)
    let mut souvenirs_out: Vec<SouvenirDef> = Vec::new();
    let mut hero_anchor_souvenirs: HashMap<u16, Vec<String>> = HashMap::new();
    if let Some(arr) = souvenirs_v.as_array() {
        for row in arr {
            let Some(sid) = row.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            if sid.is_empty() {
                continue;
            }
            let raw_zh = row
                .get("name_zh")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| row.get("name_en").and_then(|v| v.as_str()))
                .unwrap_or(sid);
            let zh_name = sanitize_visible_name(raw_zh, "迷乱奇境纪念品");
            let desc_zh = row.get("description_zh").and_then(|v| v.as_str()).unwrap_or("");
            let desc_en = row.get("description_en").and_then(|v| v.as_str()).unwrap_or("");

            let mut core_hids: Vec<u16> = Vec::new();
            if let Some(hc) = row.get("heroes_core").and_then(|v| v.as_array()) {
                for h in hc {
                    if let Some(npc) = h.as_str() {
                        if let Some(&hid) = npc_to_id.get(&npc.to_ascii_lowercase()) {
                            if !core_hids.contains(&hid) {
                                core_hids.push(hid);
                            }
                        }
                    }
                }
            }
            let mut flex_hids: Vec<u16> = Vec::new();
            if let Some(hf) = row.get("heroes_flex").and_then(|v| v.as_array()) {
                for h in hf {
                    if let Some(npc) = h.as_str() {
                        if let Some(&hid) = npc_to_id.get(&npc.to_ascii_lowercase()) {
                            if !core_hids.contains(&hid) && !flex_hids.contains(&hid) {
                                flex_hids.push(hid);
                            }
                        }
                    }
                }
            }

            let explicit_hero_id = row
                .get("hero")
                .or_else(|| row.get("target_hero"))
                .and_then(|v| v.as_str())
                .and_then(|n| npc_to_id.get(&n.to_ascii_lowercase()).copied());
            let hero_id = explicit_hero_id.or_else(|| {
                if core_hids.len() == 1 {
                    Some(core_hids[0])
                } else {
                    None
                }
            });

            let wr = item_wr_map.get(sid).copied().unwrap_or(0.52);
            let is_route_anchor =
                hero_id.is_some() || (!core_hids.is_empty() && core_hids.len() <= 6) || wr >= 0.54;
            let mut weights = Vec::new();
            for &hid in &core_hids {
                if let Some(aid) = hero_primary_arch.get(&hid) {
                    weights.push((aid.clone(), 0.90));
                }
                hero_anchor_souvenirs
                    .entry(hid)
                    .or_default()
                    .push(sid.to_string());
            }
            for &hid in &flex_hids {
                if let Some(aid) = hero_primary_arch.get(&hid) {
                    weights.push((aid.clone(), 0.45));
                }
            }
            if let Some(hid) = explicit_hero_id {
                if !core_hids.contains(&hid) {
                    if let Some(aid) = hero_primary_arch.get(&hid) {
                        weights.push((aid.clone(), 1.0));
                    }
                    hero_anchor_souvenirs
                        .entry(hid)
                        .or_default()
                        .push(sid.to_string());
                }
            }

            let short_tag = classify_souvenir_short_tag(sid, &zh_name, desc_zh, desc_en);

            let icon_id = next_icon_id;
            next_icon_id = next_icon_id.saturating_add(1);
            souvenirs_out.push(SouvenirDef {
                souvenir_id: sid.to_string(),
                icon_id,
                zh_name,
                hero_id,
                is_route_anchor,
                d5_winrate: wr,
                archetype_weights: weights,
                short_tag: sanitize_short_tag(short_tag, "综合增益"),
            });
        }
    }

    // Wire discovered hero-specific souvenirs into their primary archetype's `core_souvenirs`
    for arch in &mut archetypes_out {
        if let Some(sids) = hero_anchor_souvenirs.get(&arch.hero_id) {
            for sid in sids.iter().take(4) {
                if !arch.core_souvenirs.contains(sid) {
                    arch.core_souvenirs.push(sid.clone());
                }
            }
        }
    }

    // 6. Parse high-value Affixes with unambiguous Chinese suffixes (0 duplicate zh_name)
    let mut affixes_out: Vec<AffixDef> = Vec::new();
    let mut used_affix_names: HashSet<String> = HashSet::new();
    if let Some(arr) = affixes_v.as_array() {
        for row in arr.iter().take(240) {
            let Some(aid) = row.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            if aid.is_empty() {
                continue;
            }
            let raw_name = row
                .get("name_zh")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    row.get("target_name_zh")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                })
                .or_else(|| row.get("target_name_en").and_then(|v| v.as_str()))
                .unwrap_or("技能强化");

            let stat0 = row
                .get("stats")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first());
            let stat_label_zh = stat0
                .and_then(|s| s.get("stat_label_zh"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let stat_key = stat0
                .and_then(|s| s.get("stat_key"))
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let mut zh_name = format_affix_zh_name(raw_name, stat_label_zh, stat_key, aid);
            if !used_affix_names.insert(zh_name.clone()) {
                // Disambiguate using raw cleaned stat_label_zh if different, else concise Chinese ordinal
                let extra = sanitize_visible_name(
                    stat_label_zh.trim().trim_end_matches(&[':', '：', '%', ' '][..]),
                    "",
                );
                let alt = if !extra.is_empty() && !zh_name.ends_with(&extra) {
                    format!(
                        "{}·{}",
                        sanitize_visible_name(raw_name, "技能强化"),
                        extra.chars().filter(|c| !c.is_whitespace()).take(6).collect::<String>()
                    )
                } else {
                    String::new()
                };
                if !alt.is_empty() && used_affix_names.insert(alt.clone()) {
                    zh_name = alt;
                } else {
                    for ord in ["二", "三", "四", "五", "六"] {
                        let cand = format!("{zh_name}{ord}");
                        if used_affix_names.insert(cand.clone()) {
                            zh_name = cand;
                            break;
                        }
                    }
                }
            }

            let tier = row
                .get("tier")
                .and_then(|v| v.as_u64())
                .unwrap_or(2)
                .clamp(1, 5) as u8;
            let hero_id = row
                .get("target_hero")
                .and_then(|v| v.as_str())
                .and_then(|n| npc_to_id.get(&n.to_ascii_lowercase()).copied());

            let mut weights = Vec::new();
            if let Some(hid) = hero_id {
                if let Some(primary) = hero_primary_arch.get(&hid) {
                    weights.push((primary.clone(), 0.8));
                }
            }

            let short_tag = classify_affix_short_tag(stat_label_zh, stat_key, aid);

            let icon_id = next_icon_id;
            next_icon_id = next_icon_id.saturating_add(1);
            affixes_out.push(AffixDef {
                affix_id: aid.to_string(),
                icon_id,
                zh_name,
                tier,
                archetype_weights: weights,
                short_tag: sanitize_short_tag(short_tag, "技能强化"),
            });
        }
    }

    // 7. Allocate sequential ability_icon_ids (starting at 626) for all 31 heroes x 4 abilities
    // and propagate each hero's 4 ability_icon_ids to all its archetypes.
    let mut hero_abil_icons: HashMap<u16, [u16; 4]> = HashMap::with_capacity(heroes_out.len());
    for h in &mut heroes_out {
        let mut ids = [0u16; 4];
        for slot in &mut ids {
            *slot = next_icon_id;
            next_icon_id = next_icon_id.saturating_add(1);
        }
        h.ability_icon_ids = ids;
        hero_abil_icons.insert(h.hero_id, ids);
    }
    for arch in &mut archetypes_out {
        if let Some(&ids) = hero_abil_icons.get(&arch.hero_id) {
            arch.ability_icon_ids = ids;
        }
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let catalog = RpgCatalog {
        schema_version: RPG_CATALOG_SCHEMA_VERSION,
        game_patch: "7.42a".to_string(),
        updated_at: format!("unix:{now_secs}"),
        attribution: "Rules, stats & icons derived from SteamDatabase/GameTracking-Dota2, umidsodikov/midway-of-madness-plus (MIT), and highestop/dota2-midway-of-madness (MIT)".to_string(),
        reroll_base_cost: 150,
        heroes: heroes_out,
        items: items_map.into_values().collect(),
        souvenirs: souvenirs_out,
        affixes: affixes_out,
        archetypes: archetypes_out,
    };

    // MANDATORY copy_lint gate before writing catalog!
    let violations = lint_catalog(&catalog);
    if !violations.is_empty() {
        for v in violations.iter().take(20) {
            eprintln!("copy_lint violation [{}]: `{}` -> {}", v.field, v.text, v.reason);
        }
        return Err(format!(
            "copy_lint failed with {} violation(s); aborting assets/rpg_catalog.json bake",
            violations.len()
        ));
    }

    let out_path = root.join("assets").join("rpg_catalog.json");
    let json = serde_json::to_string(&catalog).map_err(|e| e.to_string())?;
    fs::write(&out_path, &json).map_err(|e| e.to_string())?;
    println!(
        "Baked {} ({} heroes, {} items, {} souvenirs, {} affixes, {} archetypes, {:.1} KB, copy_lint=0 violations)",
        out_path.display(),
        catalog.heroes.len(),
        catalog.items.len(),
        catalog.souvenirs.len(),
        catalog.affixes.len(),
        catalog.archetypes.len(),
        json.len() as f64 / 1024.0
    );
    Ok(())
}

/// Bake `assets/rpg_icons.bin` (`FPA1` format) from `assets/rpg_catalog.json`.
/// Downloads official Steam CDN item icons for standard Dota 2 items (with cache) and synthesizes
/// crisp forged-iron bronze/emerald emblems for mode-specific antiques, souvenirs, and affixes.
pub fn cmd_build_rpg_icons(root: &Path, args: &[String]) -> Result<(), String> {
    let mut quality = 80u8;
    let mut offline_only = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--quality" => {
                if let Some(q) = args.get(i + 1).and_then(|s| s.parse::<u8>().ok()) {
                    quality = q.clamp(60, 98);
                    i += 2;
                    continue;
                }
            }
            "--offline" => {
                offline_only = true;
            }
            _ => {}
        }
        i += 1;
    }

    let catalog_path = root.join("assets").join("rpg_catalog.json");
    let bytes = fs::read(&catalog_path)
        .map_err(|e| format!("Failed to read {}: {e} (run fetch-rpg-data first)", catalog_path.display()))?;
    let catalog: RpgCatalog =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid rpg_catalog.json: {e}"))?;

    let cache_dir = root.join("target").join("rpg_icon_cache");
    fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;

    // Load existing `assets/rpg_icons.bin` if present so real Valve/Steam CDN icons are NEVER lost
    // even when running `--offline` after `target/` cleanup.
    let existing_atlas_bytes = fs::read(root.join("assets").join("rpg_icons.bin")).ok();
    let existing_atlas = existing_atlas_bytes
        .as_deref()
        .and_then(|b| PortraitAtlas::parse(b).ok());

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .user_agent("Fulcrum/0.1.0")
        .build();

    let mut entries: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut cdn_hits = 0usize;
    let mut synth_hits = 0usize;
    let mut item_real_hits = 0usize;
    let mut antique_total = 0usize;
    let mut antique_real_hits = 0usize;
    let mut souv_real_hits = 0usize;
    let mut affix_real_hits = 0usize;
    let mut ability_real_hits = 0usize;
    let mut missed_items: Vec<String> = Vec::new();

    // Load MIT `highestop/dota2-midway-of-madness` tree index (cached in target/rpg_cache/highestop_tree.json)
    // to resolve content-hashed `.webp` icon, item, component, augment & ability filenames deterministically.
    let mut highestop_icons: HashMap<String, String> = HashMap::new();
    let mut highestop_abilities: HashMap<String, String> = HashMap::new();
    let highestop_tree_cache = root.join("target").join("rpg_cache").join("highestop_tree.json");
    if let Ok(tree_v) = fetch_cached_json(&agent, HIGHESTOP_TREE_API, &highestop_tree_cache, offline_only) {
        if let Some(arr) = tree_v.get("tree").and_then(|v| v.as_array()) {
            // Pass 1: primary Dark Carnival icons (`site/assets/icons/` has all 31 antiques & souvenirs)
            for node in arr {
                let Some(path) = node.get("path").and_then(|v| v.as_str()) else {
                    continue;
                };
                if let Some(fname) = path.strip_prefix("site/assets/icons/") {
                    if let Some(stem) = strip_highestop_webp_hash(fname) {
                        highestop_icons.insert(stem, path.to_string());
                    }
                } else if let Some(fname) = path.strip_prefix("site/assets/abilities/") {
                    if let Some(stem) = strip_highestop_webp_hash(fname) {
                        highestop_abilities.insert(stem, path.to_string());
                    }
                }
            }
            // Pass 2: mode-specific items, components, and augment tools
            for node in arr {
                let Some(path) = node.get("path").and_then(|v| v.as_str()) else {
                    continue;
                };
                for prefix in [
                    "site/assets/sim-items/",
                    "site/assets/components/",
                    "site/assets/augments/",
                ] {
                    if let Some(fname) = path.strip_prefix(prefix) {
                        if let Some(stem) = strip_highestop_webp_hash(fname) {
                            highestop_icons.entry(stem).or_insert_with(|| path.to_string());
                        }
                    }
                }
            }
        }
    }
    println!(
        "Indexed highestop/dota2-midway-of-madness (MIT): {} item/antique/souvenir icons, {} ability icons",
        highestop_icons.len(),
        highestop_abilities.len()
    );

    // Load affix_id -> target_id (Valve ability name) map from cached affixes.json for real Valve ability icons
    let mut affix_ability_map: HashMap<String, String> = HashMap::new();
    let affixes_cache = root.join("target").join("rpg_cache").join("affixes.json");
    if let Ok(txt) = fs::read_to_string(&affixes_cache) {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&txt) {
            for row in arr {
                if let (Some(id), Some(tid)) = (
                    row.get("id").and_then(|v| v.as_str()),
                    row.get("target_id").and_then(|v| v.as_str()),
                ) {
                    if !tid.is_empty() {
                        affix_ability_map.insert(id.to_string(), tid.to_string());
                    }
                }
            }
        }
    }

    let preserved_real_icon = |icon_id: u16, kind: u8, zh_name: &str, entity_id: &str| -> Option<Vec<u8>> {
        let existing = existing_atlas.as_ref()?.get(icon_id)?;
        // Check if existing bytes were generated by the legacy 8-bit pixel synth (at default Q=80)
        // or by the current forged-iron bronze emblem synth; if neither, it is a genuine Valve CDN icon.
        if let Ok(legacy) = legacy_synthesize_pixel_icon(icon_id, kind, 80) {
            if existing == legacy.as_slice() {
                return None;
            }
        }
        if let Ok(cur_synth) = synthesize_forged_icon(icon_id, kind, zh_name, entity_id, quality) {
            if existing == cur_synth.as_slice() {
                return None;
            }
        }
        Some(existing.to_vec())
    };

    // 1. Items (standard Dota 2 items + all 31 Dark Carnival antiques + mode-specific items:
    //    try cache -> preserved atlas -> Valve CDN -> MIT highestop WebP -> forged emblem)
    for it in &catalog.items {
        if it.is_antique {
            antique_total += 1;
        }
        let kind = if it.is_antique { 1 } else { 0 };
        let mut candidates: Vec<String> = Vec::new();
        if let Some(stripped) = it.item_id.strip_prefix("item_dc_") {
            candidates.push(stripped.to_string());
        }
        if let Some(stripped) = it.item_id.strip_prefix("item_") {
            candidates.push(stripped.to_string());
            // Tiered items like necronomicon_4 -> fallback to necronomicon_3
            if stripped == "necronomicon_4" {
                candidates.push("necronomicon_3".to_string());
            }
        }

        let mut mit_keys: Vec<String> = vec![it.item_id.clone()];
        if let Some(stripped) = it.item_id.strip_prefix("item_dc_") {
            mit_keys.push(format!("item_{stripped}"));
        }
        if let Some(suffix) = it.item_id.strip_prefix("item_dark_carnival_socket_tool_") {
            mit_keys.push(format!("tool_{suffix}"));
        }
        if let Some(suffix) = it.item_id.strip_prefix("item_affix_") {
            mit_keys.push(suffix.to_string());
        }

        let mit_cache = cache_dir.join(format!("item_mit_{}.jpg", it.item_id));
        let mut fetched: Option<Vec<u8>> = fs::read(&mit_cache).ok();
        if fetched.is_none() {
            for short in &candidates {
                let cache_file = cache_dir.join(format!("item_{short}.jpg"));
                if let Ok(b) = fs::read(&cache_file) {
                    fetched = Some(b);
                    break;
                }
                let legacy_cache = cache_dir.join(format!("{short}.jpg"));
                if let Ok(b) = fs::read(&legacy_cache) {
                    fetched = Some(b);
                    break;
                }
            }
        }
        if fetched.is_none() {
            fetched = preserved_real_icon(it.icon_id, kind, &it.zh_name, &it.item_id);
        }
        if fetched.is_none() && !offline_only {
            for short in &candidates {
                let cache_file = cache_dir.join(format!("item_{short}.jpg"));
                let url = format!(
                    "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/items/{short}.png"
                );
                if let Ok(b) = fetch_and_encode_item_icon(&agent, &url, quality) {
                    let _ = fs::write(&cache_file, &b);
                    fetched = Some(b);
                    break;
                }
            }
        }
        if fetched.is_none() && !offline_only {
            for key in &mit_keys {
                if let Some(rel_path) = highestop_icons.get(key) {
                    let url = format!("{HIGHESTOP_RAW_BASE}/{rel_path}");
                    if let Ok(b) = fetch_and_encode_item_icon(&agent, &url, quality) {
                        let _ = fs::write(&mit_cache, &b);
                        fetched = Some(b);
                        break;
                    }
                }
            }
        }

        let jpeg = if let Some(b) = fetched {
            cdn_hits += 1;
            item_real_hits += 1;
            if it.is_antique {
                antique_real_hits += 1;
            }
            b
        } else {
            missed_items.push(format!("{} ({}{})", it.item_id, it.zh_name, if it.is_antique { ", ANTIQUE" } else { "" }));
            synth_hits += 1;
            synthesize_forged_icon(it.icon_id, kind, &it.zh_name, &it.item_id, quality)?
        };
        entries.push((it.icon_id, jpeg));
    }

    // 2. Souvenirs (MIT highestop/dota2-midway-of-madness WebP -> 48x48 JPEG, Valve CDN fallback, else forged emblem)
    for s in &catalog.souvenirs {
        let mut fetched: Option<Vec<u8>> = None;
        let mit_cache = cache_dir.join(format!("souv_mit_{}.jpg", s.souvenir_id));
        if let Ok(b) = fs::read(&mit_cache) {
            fetched = Some(b);
        }
        if fetched.is_none() && !offline_only {
            if let Some(rel_path) = highestop_icons.get(&s.souvenir_id) {
                let url = format!("{HIGHESTOP_RAW_BASE}/{rel_path}");
                if let Ok(b) = fetch_and_encode_icon(&agent, &url, 48, 48, quality) {
                    let _ = fs::write(&mit_cache, &b);
                    fetched = Some(b);
                }
            }
        }
        if fetched.is_none() && !offline_only {
            if let Some(short) = s.souvenir_id.strip_prefix("item_dark_carnival_relic_") {
                let url = format!(
                    "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/items/{short}.png"
                );
                if let Ok(b) = fetch_and_encode_icon(&agent, &url, 48, 48, quality) {
                    let _ = fs::write(&mit_cache, &b);
                    fetched = Some(b);
                }
            }
        }
        if fetched.is_none() {
            fetched = preserved_real_icon(s.icon_id, 2, &s.zh_name, &s.souvenir_id);
        }
        if let Some(b) = fetched {
            cdn_hits += 1;
            souv_real_hits += 1;
            entries.push((s.icon_id, b));
        } else {
            synth_hits += 1;
            entries.push((
                s.icon_id,
                synthesize_forged_icon(s.icon_id, 2, &s.zh_name, &s.souvenir_id, quality)?,
            ));
        }
    }

    // 3. Affixes (preserve real Valve Dota 2 hero ability icons, else anti-aliased forged-iron seal)
    for a in &catalog.affixes {
        let mut fetched: Option<Vec<u8>> = None;
        if let Some(ability_id) = affix_ability_map.get(&a.affix_id) {
            let cache_file = cache_dir.join(format!("abil_{ability_id}.jpg"));
            if let Ok(b) = fs::read(&cache_file) {
                fetched = Some(b);
            }
        }
        if fetched.is_none() {
            fetched = preserved_real_icon(a.icon_id, 3, &a.zh_name, &a.affix_id);
        }
        if fetched.is_none() && !offline_only {
            if let Some(ability_id) = affix_ability_map.get(&a.affix_id) {
                let cache_file = cache_dir.join(format!("abil_{ability_id}.jpg"));
                let url = format!(
                    "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/abilities/{ability_id}.png"
                );
                if let Ok(b) = fetch_and_encode_item_icon(&agent, &url, quality) {
                    let _ = fs::write(&cache_file, &b);
                    fetched = Some(b);
                } else {
                    for key in [ability_id.as_str(), &format!("{ability_id}_dc")] {
                        if let Some(rel_path) = highestop_abilities.get(key) {
                            let mit_url = format!("{HIGHESTOP_RAW_BASE}/{rel_path}");
                            if let Ok(b) = fetch_and_encode_item_icon(&agent, &mit_url, quality) {
                                let _ = fs::write(&cache_file, &b);
                                fetched = Some(b);
                                break;
                            }
                        }
                    }
                }
            }
        }
        if let Some(b) = fetched {
            cdn_hits += 1;
            affix_real_hits += 1;
            entries.push((a.icon_id, b));
        } else {
            synth_hits += 1;
            entries.push((
                a.icon_id,
                synthesize_forged_icon(a.icon_id, 3, &a.zh_name, &a.affix_id, quality)?,
            ));
        }
    }

    // 4. Hero Abilities (31 heroes x 4 skills = 124 official square 48x48 JPEG icons:
    // Valve CDN PNG first, then MIT highestop WebP fallback for Dark Carnival _dc / new heroes)
    for hero in &catalog.heroes {
        let abil_names = ability_icon_names_for_hero(&hero.npc_name);
        for (slot_idx, &icon_id) in hero.ability_icon_ids.iter().enumerate() {
            if icon_id == 0 {
                continue;
            }
            let abil_name = abil_names[slot_idx];
            let cache_file = cache_dir.join(format!("hero_abil_{abil_name}.jpg"));
            let mut fetched: Option<Vec<u8>> = fs::read(&cache_file).ok();

            if fetched.is_none() {
                fetched = preserved_real_icon(icon_id, 3, &hero.zh_name, abil_name);
            }
            if fetched.is_none() && !offline_only {
                let cdn_url = format!(
                    "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/abilities/{abil_name}.png"
                );
                if let Ok(b) = fetch_and_encode_icon(&agent, &cdn_url, 48, 48, quality) {
                    let _ = fs::write(&cache_file, &b);
                    fetched = Some(b);
                }
            }
            if fetched.is_none() && !offline_only {
                let mut mit_keys: Vec<String> = vec![
                    abil_name.to_string(),
                    format!("{abil_name}_dc"),
                ];
                if abil_name == "marci_guardian" {
                    mit_keys.push("marci_bodyguard_dc".to_string());
                } else if abil_name == "mirana_invis" {
                    mit_keys.push("mirana_solar_flare".to_string());
                }
                for key in &mit_keys {
                    if let Some(rel_path) = highestop_abilities.get(key) {
                        let mit_url = format!("{HIGHESTOP_RAW_BASE}/{rel_path}");
                        if let Ok(b) = fetch_and_encode_icon(&agent, &mit_url, 48, 48, quality) {
                            let _ = fs::write(&cache_file, &b);
                            fetched = Some(b);
                            break;
                        }
                    }
                }
            }

            if let Some(b) = fetched {
                cdn_hits += 1;
                ability_real_hits += 1;
                entries.push((icon_id, b));
            } else {
                eprintln!(
                    "WARNING: missed ability icon for {} slot {} ({})",
                    hero.npc_name, slot_idx, abil_name
                );
                synth_hits += 1;
                entries.push((
                    icon_id,
                    synthesize_forged_icon(icon_id, 3, &hero.zh_name, abil_name, quality)?,
                ));
            }
        }
    }

    entries.sort_by_key(|(id, _)| *id);
    entries.dedup_by_key(|(id, _)| *id);

    let bin = encode_atlas(&entries)?;
    let parsed = PortraitAtlas::parse(&bin)?;
    if parsed.len() != entries.len() {
        return Err("rpg_icons.bin roundtrip count mismatch".into());
    }

    let out_path = root.join("assets").join("rpg_icons.bin");
    fs::write(&out_path, &bin).map_err(|e| e.to_string())?;
    println!(
        "Baked {} ({} icons: {} real [items {}/{}, antiques {}/{}, souvenirs {}/{}, affixes {}/{}, abilities {}/{}] + {} forged emblems, {:.1} KB)",
        out_path.display(),
        entries.len(),
        cdn_hits,
        item_real_hits,
        catalog.items.len(),
        antique_real_hits,
        antique_total,
        souv_real_hits,
        catalog.souvenirs.len(),
        affix_real_hits,
        catalog.affixes.len(),
        ability_real_hits,
        catalog.heroes.len() * 4,
        synth_hits,
        bin.len() as f64 / 1024.0
    );
    if !missed_items.is_empty() {
        println!("Remaining forged-emblem items ({}): {}", missed_items.len(), missed_items.join(", "));
    }
    Ok(())
}

fn strip_highestop_webp_hash(fname: &str) -> Option<String> {
    let base = fname.strip_suffix(".webp")?;
    if let Some((stem, hash)) = base.rsplit_once('-') {
        if hash.len() == 8 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(stem.to_string());
        }
    }
    Some(base.to_string())
}

fn fetch_and_encode_item_icon(agent: &ureq::Agent, url: &str, quality: u8) -> Result<Vec<u8>, String> {
    fetch_and_encode_icon(agent, url, 48, 36, quality)
}

fn fetch_and_encode_icon(
    agent: &ureq::Agent,
    url: &str,
    w: u32,
    h: u32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let mut backoff = 600u64;
    let mut raw = Vec::new();
    let mut last_err = String::new();
    for attempt in 0..4 {
        match agent.get(url).call() {
            Ok(resp) => {
                raw.clear();
                std::io::Read::read_to_end(&mut resp.into_reader(), &mut raw)
                    .map_err(|e| e.to_string())?;
                last_err.clear();
                break;
            }
            Err(ureq::Error::Status(404, _)) => {
                return Err(format!("404 not found: {url}"));
            }
            Err(e) => {
                last_err = e.to_string();
                if attempt < 3 {
                    std::thread::sleep(Duration::from_millis(backoff));
                    backoff = (backoff * 2).min(4000);
                }
            }
        }
    }
    if !last_err.is_empty() {
        return Err(last_err);
    }
    let img = image::load_from_memory(&raw).map_err(|e| e.to_string())?;
    let resized = img.resize_exact(w, h, FilterType::Lanczos3).to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(&DynamicImage::ImageRgb8(resized))
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

/// Legacy 8-bit pixel rune generator kept solely to identify old procedural placeholders inside
/// an existing `assets/rpg_icons.bin` so all 349 genuine Valve/Steam CDN icons are preserved intact.
fn legacy_synthesize_pixel_icon(seed: u16, kind: u8, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (48u32, 36u32);
    let mut img = RgbaImage::new(w, h);
    let (bg, accent, secondary, border) = match kind {
        1 => ([18, 35, 27], [78, 168, 116], [46, 112, 78], [62, 142, 99]),
        2 => ([34, 29, 20], [184, 151, 88], [130, 102, 56], [111, 90, 53]),
        3 => ([27, 31, 39], [196, 156, 96], [118, 132, 158], [85, 72, 48]),
        _ => ([19, 22, 28], [156, 150, 137], [96, 92, 84], [59, 49, 32]),
    };

    let mut hval = (seed as u32).wrapping_mul(0x9E37_79B1) ^ ((kind as u32) << 16);
    hval ^= hval >> 13;
    hval = hval.wrapping_mul(0x85EB_CA6B);
    hval ^= hval >> 16;

    let mod_r = ((hval & 0x1F) as i32) - 16;
    let mod_g = (((hval >> 5) & 0x1F) as i32) - 16;
    let mod_b = (((hval >> 10) & 0x1F) as i32) - 16;
    let accent_mod = [
        (accent[0] as i32 + mod_r).clamp(24, 240) as u8,
        (accent[1] as i32 + mod_g).clamp(24, 240) as u8,
        (accent[2] as i32 + mod_b).clamp(24, 240) as u8,
    ];

    for y in 0..h {
        for x in 0..w {
            let is_border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            let px = if is_border {
                border
            } else if x >= 8 && x < 40 && y >= 6 && y < 30 {
                let gx = (x - 8) / 4;
                let gy = (y - 6) / 4;
                let mx = if gx < 4 { gx } else { 7 - gx };
                let bit_idx = (gy * 4 + mx) % 24;
                let primary_on = ((hval >> bit_idx) & 1) != 0;
                let sec_on = (((hval.rotate_right(7)) >> bit_idx) & 1) != 0;
                if primary_on {
                    accent_mod
                } else if sec_on {
                    secondary
                } else {
                    bg
                }
            } else {
                bg
            };
            img.put_pixel(x, y, Rgba([px[0], px[1], px[2], 255]));
        }
    }

    let rgb = DynamicImage::ImageRgba8(img).to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(&DynamicImage::ImageRgb8(rgb))
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

#[derive(Clone, Copy)]
enum EmblemMotif {
    ArmorShield,
    CrossedBlades,
    RingChalice,
    StaffGem,
    StarCrest,
    RuneSeal,
}

fn classify_emblem_motif(zh_name: &str, entity_id: &str, kind: u8) -> EmblemMotif {
    let lower = entity_id.to_ascii_lowercase();
    let has_any = |keys: &[&str]| keys.iter().any(|k| zh_name.contains(k) || lower.contains(k));

    if has_any(&[
        "铠甲", "护甲", "胸甲", "板甲", "战甲", "盾", "甲", "盔", "披风", "斗篷", "披巾", "armor",
        "mail", "shield", "cuirass", "plate", "helm", "cloak", "vest", "guard",
    ]) {
        return EmblemMotif::ArmorShield;
    }
    if has_any(&[
        "剑", "刃", "刀", "斧", "锤", "矛", "戟", "弓", "弩", "爪", "匕", "斩", "镰", "sword",
        "blade", "axe", "hammer", "bow", "dagger", "claw", "spear", "lance", "scythe",
    ]) {
        return EmblemMotif::CrossedBlades;
    }
    if has_any(&[
        "戒", "环", "冠", "圣杯", "杯", "瓶", "壶", "链", "符", "印", "徽", "ring", "crown",
        "chalice", "amulet", "bottle", "talisman", "pendant", "circlet",
    ]) {
        return EmblemMotif::RingChalice;
    }
    if has_any(&[
        "杖", "法", "球", "晶", "石", "书", "卷", "魔", "秘", "魂", "玉", "staff", "wand", "orb",
        "gem", "crystal", "tome", "scroll", "scepter", "arcane", "soul",
    ]) {
        return EmblemMotif::StaffGem;
    }
    match kind {
        2 => EmblemMotif::StarCrest,
        3 => EmblemMotif::RuneSeal,
        1 => EmblemMotif::ArmorShield,
        _ => EmblemMotif::RingChalice,
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Signed distance to a rounded/chamfered rectangle centered at origin with half-extents `(hx, hy)` and chamfer `c`.
#[inline]
fn sd_chamfer_box(px: f32, py: f32, hx: f32, hy: f32, c: f32) -> f32 {
    let ax = px.abs();
    let ay = py.abs();
    let d_box = (ax - hx).max(ay - hy);
    let d_diag = (ax + ay - (hx + hy - c)) * std::f32::consts::FRAC_1_SQRT_2;
    d_box.max(d_diag)
}

/// Signed distance to a line segment from `(ax, ay)` to `(bx, by)`.
#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

/// Anti-aliased 4x-supersampled (192x144 -> 48x36 Lanczos3) Forged-Iron & Weathered-Bronze emblem JPEG
/// for antiques, souvenirs, and affixes without official Valve CDN artwork.
fn synthesize_forged_icon(
    seed: u16,
    kind: u8,
    zh_name: &str,
    entity_id: &str,
    quality: u8,
) -> Result<Vec<u8>, String> {
    let (sw, sh) = (192u32, 144u32);
    let wf = sw as f32;
    let hf = sh as f32;
    let cx = wf * 0.5;
    let cy = hf * 0.5;

    let motif = classify_emblem_motif(zh_name, entity_id, kind);

    // Deterministic per-seed hash for subtle unique ornament & restrained highlight variation
    let mut hval = (seed as u32).wrapping_mul(0x9E37_79B1) ^ ((kind as u32) << 16);
    hval ^= hval >> 13;
    hval = hval.wrapping_mul(0x85EB_CA6B);
    hval ^= hval >> 16;

    // Restrained forged-iron palette (strictly aligned with HUD obsidian & weathered bronze)
    let bg_outer = [17.0f32, 21.0, 27.0]; // #11151B
    let bg_inner = [27.0f32, 32.0, 41.0]; // #1B2029
    let bg_deep = [10.0f32, 12.0, 16.0];  // #0A0C10
    let bronze_hi = [208.0f32, 176.0, 110.0]; // lit bronze highlight
    let bronze_mid = [184.0f32, 151.0, 88.0]; // #B89758
    let bronze_dim = [111.0f32, 90.0, 53.0];  // #6F5A35
    let bronze_shd = [68.0f32, 55.0, 34.0];
    let steel_hi = [228.0f32, 220.0, 204.0];  // forged ivory-steel specular

    // Restrained accent glow (gold / emerald / crimson / arcane slate)
    let accent_glow: [f32; 3] = match (motif, hval % 4) {
        (EmblemMotif::ArmorShield, 0 | 1) => [78.0, 168.0, 116.0],  // restrained radiant emerald
        (EmblemMotif::CrossedBlades, 0 | 1) => [186.0, 74.0, 68.0], // restrained dire crimson
        (EmblemMotif::StaffGem, 0 | 1) => [102.0, 148.0, 198.0],    // restrained arcane azure
        (_, 2) => [78.0, 168.0, 116.0],
        (_, 3) => [186.0, 74.0, 68.0],
        _ => [206.0, 170.0, 98.0],                                   // forged warm gold
    };

    // Subtle per-seed ornament flags so every icon stays distinct for NCC matching
    let has_halo_ring = (hval & 1) == 0;
    let has_side_wings = ((hval >> 1) & 1) == 1;
    let has_diag_filigree = ((hval >> 2) & 1) == 1;
    let pip_count = 1 + ((hval >> 3) % 3) as i32; // 1..=3 top/bottom micro-pips
    let scale_var = 0.94 + (((hval >> 5) & 0xF) as f32 / 15.0) * 0.12; // 0.94..1.06

    let mut img = RgbaImage::new(sw, sh);

    for y in 0..sh {
        for x in 0..sw {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let dx = fx - cx;
            let dy = fy - cy;

            // 1. Deep Obsidian Radial Gradient Background (#1B2029 -> #11151B -> #0A0C10)
            let gx = dx / (wf * 0.55);
            let gy = (dy + 10.0) / (hf * 0.58);
            let rad = (gx * gx + gy * gy).sqrt();
            let mut col = lerp_rgb(bg_inner, bg_outer, smoothstep(0.0, 0.85, rad));
            col = lerp_rgb(col, bg_deep, smoothstep(0.75, 1.35, rad) * 0.65);

            // Restrained central radial ambient bloom behind artifact
            let bloom_r = ((dx * dx + dy * dy).sqrt() / 62.0).min(1.5);
            let bloom = (1.0 - smoothstep(0.0, 1.15, bloom_r)) * 0.18;
            col = lerp_rgb(col, accent_glow, bloom);

            // 2. Subtle inner backing ornament (halo ring / side wings / diagonal filigree)
            if has_halo_ring {
                let d_ring = ((dx * dx + dy * dy).sqrt() - 44.0 * scale_var).abs() - 1.4;
                let a = 1.0 - smoothstep(-1.0, 1.2, d_ring);
                col = lerp_rgb(col, bronze_shd, a * 0.65);
            }
            if has_side_wings {
                let d_wing = sd_segment(dx.abs(), dy.abs(), 44.0, 0.0, 62.0, 14.0) - 1.6;
                let a = 1.0 - smoothstep(-1.0, 1.2, d_wing);
                col = lerp_rgb(col, bronze_dim, a * 0.55);
            }
            if has_diag_filigree {
                let d_fil = sd_segment(dx.abs(), dy.abs(), 52.0, 32.0, 66.0, 44.0) - 1.5;
                let a = 1.0 - smoothstep(-1.0, 1.2, d_fil);
                col = lerp_rgb(col, bronze_dim, a * 0.55);
            }

            // 3. Central Sculpted Geometric Artifact Relief
            let sx = dx / scale_var;
            let sy = dy / scale_var;

            // Compute signed distance to main bronze relief, inner dark recess, and central inlaid gem
            let (d_metal, d_recess, d_gem, light_bias) = match motif {
                EmblemMotif::ArmorShield => {
                    // Heater shield silhouette: flat/slightly arched top, tapering bottom point
                    let ny = sy / 44.0; // -1..1
                    let half_w = if ny < -0.15 {
                        34.0
                    } else {
                        let t = ((ny + 0.15) / 1.15).clamp(0.0, 1.0);
                        34.0 * (1.0 - t * t * 0.94)
                    };
                    let top_arch = -40.0 + (sx * sx) * 0.004;
                    let d_top = top_arch - sy;
                    let d_bot = sy - 44.0;
                    let d_side = sx.abs() - half_w;
                    let d_outer = d_top.max(d_bot).max(d_side);
                    let d_inner = d_outer + 7.5;
                    let d_ridge = (sx.abs() - 2.6).max(d_outer + 3.0);
                    // Inlaid center diamond gem
                    let d_g = (sx.abs() * 1.15 + (sy + 4.0).abs()) - 12.5;
                    let metal = d_outer.max(-d_inner).min(d_ridge);
                    let shade = if sx < 0.0 { 0.35 } else { -0.25 };
                    (metal, d_inner, d_g, shade)
                }
                EmblemMotif::CrossedBlades => {
                    // Two diagonal blades crossing at origin + bronze crossguards
                    let d_b1 = sd_segment(sx, sy, -34.0, -34.0, 34.0, 34.0) - 4.4;
                    let d_b2 = sd_segment(sx, sy, 34.0, -34.0, -34.0, 34.0) - 4.4;
                    let d_g1 = sd_segment(sx, sy, -26.0, 10.0, -10.0, 26.0) - 3.2;
                    let d_g2 = sd_segment(sx, sy, 26.0, 10.0, 10.0, 26.0) - 3.2;
                    let d_blades = d_b1.min(d_b2).min(d_g1).min(d_g2);
                    let d_core = (sx.abs() + sy.abs()) - 10.5;
                    let shade = (-(sx + sy) / 60.0).clamp(-0.35, 0.35);
                    (d_blades, 100.0, d_core, shade)
                }
                EmblemMotif::RingChalice => {
                    // Forged signet ring / chalice band + crown bezel stone at top
                    let r = (sx * sx + (sy - 4.0) * (sy - 4.0)).sqrt();
                    let d_band = (r - 28.0).abs() - 6.0;
                    let d_bezel = ((sx * sx) * 0.7 + (sy + 26.0) * (sy + 26.0)).sqrt() - 13.0;
                    let d_g = (sx.abs() * 1.1 + (sy + 26.0).abs()) - 9.0;
                    let d_metal = d_band.min(d_bezel);
                    let d_inner = (r - 21.0).max(-100.0);
                    let shade = (-(sx * 0.6 + sy * 0.8) / 48.0).clamp(-0.35, 0.35);
                    (d_metal, d_inner, d_g, shade)
                }
                EmblemMotif::StaffGem => {
                    // Faceted octahedron gem cradled by a forged bronze crescent finial
                    let d_g = (sx.abs() * 1.25 + (sy + 4.0).abs() * 0.88) - 22.0;
                    let r_cres = (sx * sx + (sy - 8.0) * (sy - 8.0)).sqrt();
                    let r_cut = (sx * sx + (sy + 2.0) * (sy + 2.0)).sqrt();
                    let d_crescent = (r_cres - 34.0).max(-(r_cut - 27.0)).max(-sy - 6.0);
                    let d_stem = sd_segment(sx, sy, 0.0, 24.0, 0.0, 44.0) - 4.0;
                    let d_metal = d_crescent.min(d_stem);
                    let shade = if sx < 0.0 && sy < 0.0 {
                        0.4
                    } else if sx >= 0.0 && sy >= 0.0 {
                        -0.3
                    } else {
                        0.08
                    };
                    (d_metal, 100.0, d_g, shade)
                }
                EmblemMotif::StarCrest => {
                    // 4-point primary forged compass star + subtle diagonal secondary points
                    let d_ring = ((sx * sx + sy * sy).sqrt() - 33.0).abs() - 3.2;
                    let d_star_main = ((sx.abs().powf(0.65) + sy.abs().powf(0.65)) - 10.6) * 4.2;
                    let rx = (sx + sy) * std::f32::consts::FRAC_1_SQRT_2;
                    let ry = (sx - sy) * std::f32::consts::FRAC_1_SQRT_2;
                    let d_star_sub = ((rx.abs().powf(0.65) + ry.abs().powf(0.65)) - 7.8) * 4.2;
                    let d_metal = d_ring.min(d_star_main).min(d_star_sub);
                    let d_g = (sx.abs() + sy.abs()) - 10.0;
                    let shade = (-(sx + sy) / 52.0).clamp(-0.35, 0.35);
                    (d_metal, 100.0, d_g, shade)
                }
                EmblemMotif::RuneSeal => {
                    // Forged hexagonal arcane seal with inner chevron core
                    let ax = sx.abs();
                    let ay = sy.abs();
                    let d_hex = (ax * 0.866_025 + ay * 0.5).max(ay) - 34.0;
                    let d_hex_ring = d_hex.abs() - 3.8;
                    let d_chev1 = sd_segment(sx, sy, -18.0, 8.0, 0.0, -14.0) - 3.4;
                    let d_chev2 = sd_segment(sx, sy, 18.0, 8.0, 0.0, -14.0) - 3.4;
                    let d_metal = d_hex_ring.min(d_chev1).min(d_chev2);
                    let d_g = (sx.abs() + (sy - 10.0).abs()) - 9.5;
                    let shade = (-(sx * 0.7 + sy * 0.7) / 48.0).clamp(-0.35, 0.35);
                    (d_metal, d_hex + 4.0, d_g, shade)
                }
            };

            // Drop shadow under central relief for physical depth
            let d_shadow = d_metal.min(d_gem);
            let shadow_cov = (1.0 - smoothstep(0.0, 10.0, d_shadow)) * 0.45;
            if dx > -4.0 && dy > -4.0 {
                col = lerp_rgb(col, bg_deep, shadow_cov);
            }

            // Dark recessed interior plate (e.g. inside shield / hex seal)
            if d_recess < 2.0 {
                let cov = 1.0 - smoothstep(-1.2, 1.2, d_recess);
                let recess_col = lerp_rgb([16.0, 20.0, 26.0], accent_glow, 0.14);
                col = lerp_rgb(col, recess_col, cov);
            }

            // Forged metallic bronze relief with top-left bevel specular
            if d_metal < 2.0 {
                let cov = 1.0 - smoothstep(-1.2, 1.2, d_metal);
                let bevel = (0.5 + light_bias + (-d_metal / 8.0).clamp(0.0, 0.35)).clamp(0.0, 1.0);
                let metal_col = if bevel > 0.65 {
                    lerp_rgb(bronze_mid, steel_hi, (bevel - 0.65) / 0.35 * 0.75)
                } else {
                    lerp_rgb(bronze_shd, bronze_hi, bevel / 0.65)
                };
                col = lerp_rgb(col, metal_col, cov);
            }

            // Central inlaid faceted gem / emblem core
            if d_gem < 2.0 {
                let cov = 1.0 - smoothstep(-1.2, 1.2, d_gem);
                let facet_hi = if sx < 0.0 && sy < 4.0 {
                    0.55
                } else if sx >= 0.0 && sy >= 4.0 {
                    -0.30
                } else {
                    0.10
                };
                let gem_col = if facet_hi > 0.0 {
                    lerp_rgb(accent_glow, steel_hi, facet_hi * 0.72)
                } else {
                    lerp_rgb(accent_glow, bg_deep, -facet_hi * 0.85)
                };
                col = lerp_rgb(col, gem_col, cov);
            }

            // Subtle top/bottom etched micro-pips (1..=3) for unique per-seed visual signature
            for p in 0..pip_count {
                let px_off = (p as f32 - (pip_count as f32 - 1.0) * 0.5) * 14.0;
                let d_pip_t = ((dx - px_off).abs() + (dy + 54.0).abs()) - 2.6;
                let d_pip_b = ((dx - px_off).abs() + (dy - 54.0).abs()) - 2.6;
                let d_pip = d_pip_t.min(d_pip_b);
                if d_pip < 2.0 {
                    let cov = 1.0 - smoothstep(-1.0, 1.0, d_pip);
                    col = lerp_rgb(col, bronze_mid, cov * 0.75);
                }
            }

            // 4. 1.5px Chamfered Bronze Frame (6px thick at 4x supersampling) + recessed dark inner groove
            let d_outer_frame = sd_chamfer_box(dx, dy, cx - 2.0, cy - 2.0, 16.0);
            let d_inner_frame = sd_chamfer_box(dx, dy, cx - 8.0, cy - 8.0, 12.0);
            let d_recess_groove = sd_chamfer_box(dx, dy, cx - 11.0, cy - 11.0, 10.0);

            // Outer obsidian clip outside chamfered border
            if d_outer_frame > -1.0 {
                let out_cov = smoothstep(-1.0, 1.2, d_outer_frame);
                col = lerp_rgb(col, bg_deep, out_cov);
            }
            // Recessed dark groove just inside bronze border
            if d_inner_frame < 1.5 && d_recess_groove > -1.5 {
                let gr_cov =
                    (1.0 - smoothstep(-1.0, 1.0, d_inner_frame)) * smoothstep(-1.0, 1.0, d_recess_groove);
                col = lerp_rgb(col, bg_deep, gr_cov * 0.85);
            }
            // Chamfered bronze border band with top-left to bottom-right metallic gradient
            if d_outer_frame < 1.2 && d_inner_frame > -1.2 {
                let b_cov =
                    (1.0 - smoothstep(-1.0, 1.2, d_outer_frame)) * smoothstep(-1.2, 1.0, d_inner_frame);
                let grad_t = ((dx / wf + dy / hf) * 0.65 + 0.5).clamp(0.0, 1.0);
                let b_col = lerp_rgb(bronze_hi, bronze_dim, grad_t);
                col = lerp_rgb(col, b_col, b_cov);
            }

            img.put_pixel(
                x,
                y,
                Rgba([
                    col[0].round().clamp(0.0, 255.0) as u8,
                    col[1].round().clamp(0.0, 255.0) as u8,
                    col[2].round().clamp(0.0, 255.0) as u8,
                    255,
                ]),
            );
        }
    }

    // Lanczos3 4x downscale (192x144 -> 48x36) for silky-smooth anti-aliasing
    let down = DynamicImage::ImageRgba8(img)
        .resize_exact(48, 36, FilterType::Lanczos3)
        .to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality.max(85));
    enc.encode_image(&DynamicImage::ImageRgb8(down))
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

fn ordered_targets_from_slots(slots: &[BuildSlotSpec]) -> Vec<String> {
    let mut ordered: Vec<&BuildSlotSpec> = slots.iter().collect();
    ordered.sort_by_key(|s| s.buy_priority);
    ordered.into_iter().map(|s| s.final_item.clone()).collect()
}

fn early_transition_for(final_item: &str, items_map: &BTreeMap<String, RpgItemDef>) -> Option<String> {
    let cand = match final_item {
        "item_treads_of_ermacor" => "item_power_treads",
        "item_dc_force_boots" => "item_arcane_boots",
        "item_guardian_greaves" => "item_arcane_boots",
        "item_dc_boots_of_bearing" => "item_phase_boots",
        "item_hurricane_pike" => "item_dragon_lance",
        "item_mjollnir" => "item_maelstrom",
        "item_greater_crit" => "item_lesser_crit",
        "item_kaya_and_sange" | "item_yasha_and_kaya" => "item_kaya",
        "item_crimson_guard" => "item_vanguard",
        "item_bloodthorn" => "item_orchid",
        "item_silver_edge" => "item_invis_sword",
        "item_abyssal_blade" => "item_basher",
        "item_satanic" => "item_lifesteal",
        "item_wind_waker" => "item_cyclone",
        "item_gungir" => "item_maelstrom",
        "item_ethereal_blade" => "item_aether_lens",
        "item_bloodstone" => "item_vanguard",
        _ => return None,
    };
    items_map.contains_key(cand).then(|| cand.to_string())
}

/// Deterministic 6-slot full build chassis + consumables generator (Spec §3.2).
/// Guarantees:
/// - Exact length 6 covering Boot / Tempo / Core1 / Core2 / Antique / Survival
/// - Zero duplicate `final_item` across the 6 slots
/// - `Antique` is always an antique item in `items_map`
/// - `Survival` is always in `SURVIVAL_ITEM_POOL` and in `items_map`
fn build_six_slot_chassis(
    arch_id: &str,
    profile: ArchetypeProfile,
    raw_targets: &[String],
    preferred_antique: &str,
    top_run_items: &[(String, f32)],
    items_map: &BTreeMap<String, RpgItemDef>,
) -> (Vec<BuildSlotSpec>, Vec<ConsumablePriority>) {
    // Explicit golden builds for Hoodwink (Spec §3.2.6)
    if arch_id == "hoodwink_acorn" {
        let slots = vec![
            BuildSlotSpec {
                role: BuildSlotRole::Boot,
                early_item: Some("item_power_treads".into()),
                final_item: "item_treads_of_ermacor".into(),
                buy_priority: 1,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Tempo,
                early_item: Some("item_dragon_lance".into()),
                final_item: "item_hurricane_pike".into(),
                buy_priority: 2,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Core1,
                early_item: Some("item_maelstrom".into()),
                final_item: "item_mjollnir".into(),
                buy_priority: 3,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Core2,
                early_item: Some("item_lesser_crit".into()),
                final_item: "item_greater_crit".into(),
                buy_priority: 4,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Antique,
                early_item: None,
                final_item: "item_dc_apex".into(),
                buy_priority: 5,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Survival,
                early_item: Some("item_lifesteal".into()),
                final_item: "item_satanic".into(),
                buy_priority: 6,
            },
        ];
        let consumables = vec![
            ConsumablePriority {
                item_id: "item_aghanims_shard".into(),
                min_round: 2,
                deal_priority: 84,
                short_reason: "限时 8 折 · 优先购买".into(),
            },
            ConsumablePriority {
                item_id: "item_moon_shard".into(),
                min_round: 8,
                deal_priority: 76,
                short_reason: "后期补充攻速".into(),
            },
        ];
        return (slots, consumables);
    }

    if arch_id == "hoodwink_magic" {
        let slots = vec![
            BuildSlotSpec {
                role: BuildSlotRole::Boot,
                early_item: Some("item_arcane_boots".into()),
                final_item: "item_dc_force_boots".into(),
                buy_priority: 1,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Tempo,
                early_item: Some("item_kaya".into()),
                final_item: "item_kaya_and_sange".into(),
                buy_priority: 2,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Core1,
                early_item: None,
                final_item: "item_octarine_core".into(),
                buy_priority: 3,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Core2,
                early_item: Some("item_aether_lens".into()),
                final_item: "item_ethereal_blade".into(),
                buy_priority: 4,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Antique,
                early_item: None,
                final_item: "item_dc_arcanists_armor".into(),
                buy_priority: 5,
            },
            BuildSlotSpec {
                role: BuildSlotRole::Survival,
                early_item: None,
                final_item: "item_shivas_guard".into(),
                buy_priority: 6,
            },
        ];
        let consumables = vec![ConsumablePriority {
            item_id: "item_aghanims_shard".into(),
            min_round: 2,
            deal_priority: 84,
            short_reason: "限时 8 折 · 优先购买".into(),
        }];
        return (slots, consumables);
    }

    let mut used: HashSet<String> = HashSet::new();

    // 1. Pick Antique slot first (avoid boot antiques colliding with Boot slot)
    let antique_candidates = [
        preferred_antique,
        "item_dc_apex",
        "item_dc_arcanists_armor",
        "item_dc_penta_edged_sword",
        "item_dc_spell_prism",
        "item_dc_giants_ring",
        "item_dc_timeless_relic",
        "item_dc_paladin_sword",
        "item_dc_minotaur_horn",
    ];
    let antique_final = antique_candidates
        .iter()
        .copied()
        .find(|id| {
            items_map.get(*id).map(|d| d.is_antique).unwrap_or(false)
                && *id != "item_treads_of_ermacor"
                && *id != "item_dc_force_boots"
                && *id != "item_dc_boots_of_bearing"
        })
        .or_else(|| {
            items_map
                .values()
                .find(|d| d.is_antique)
                .map(|d| d.item_id.as_str())
        })
        .unwrap_or("item_dc_apex")
        .to_string();
    used.insert(antique_final.clone());

    // 2. Pick Boot slot by profile (Spec §3.2.1)
    let (boot_early, boot_final) = match profile {
        ArchetypeProfile::RangedPhysical => {
            if items_map.contains_key("item_treads_of_ermacor") && !used.contains("item_treads_of_ermacor") {
                (Some("item_power_treads".to_string()), "item_treads_of_ermacor".to_string())
            } else {
                (None, "item_power_treads".to_string())
            }
        }
        ArchetypeProfile::MeleePhysical => {
            if items_map.contains_key("item_treads_of_ermacor") && !used.contains("item_treads_of_ermacor") {
                (Some("item_phase_boots".to_string()), "item_treads_of_ermacor".to_string())
            } else {
                (None, "item_phase_boots".to_string())
            }
        }
        ArchetypeProfile::SpellBurst => {
            if items_map.contains_key("item_dc_force_boots") && !used.contains("item_dc_force_boots") {
                (Some("item_arcane_boots".to_string()), "item_dc_force_boots".to_string())
            } else {
                (None, "item_arcane_boots".to_string())
            }
        }
        ArchetypeProfile::FrontlineTank => {
            if raw_targets.iter().any(|t| t == "item_guardian_greaves") {
                (Some("item_arcane_boots".to_string()), "item_guardian_greaves".to_string())
            } else if items_map.contains_key("item_dc_boots_of_bearing") && !used.contains("item_dc_boots_of_bearing") {
                (Some("item_phase_boots".to_string()), "item_dc_boots_of_bearing".to_string())
            } else {
                (None, "item_phase_boots".to_string())
            }
        }
        ArchetypeProfile::AuraSupport => {
            if items_map.contains_key("item_guardian_greaves") && !used.contains("item_guardian_greaves") {
                (Some("item_arcane_boots".to_string()), "item_guardian_greaves".to_string())
            } else {
                (None, "item_arcane_boots".to_string())
            }
        }
    };
    used.insert(boot_final.clone());

    // 3. Pick Survival slot from raw_targets (if already in SURVIVAL_ITEM_POOL) else profile default (Spec §3.2.5)
    let survival_pool_for_profile: &[&str] = match profile {
        ArchetypeProfile::RangedPhysical => {
            &["item_satanic", "item_black_king_bar", "item_skadi", "item_hurricane_pike"]
        }
        ArchetypeProfile::MeleePhysical => {
            &["item_satanic", "item_black_king_bar", "item_heart", "item_assault"]
        }
        ArchetypeProfile::SpellBurst => {
            &["item_shivas_guard", "item_bloodstone", "item_black_king_bar", "item_wind_waker"]
        }
        ArchetypeProfile::FrontlineTank => {
            &["item_heart", "item_shivas_guard", "item_crimson_guard", "item_pipe"]
        }
        ArchetypeProfile::AuraSupport => {
            &["item_pipe", "item_crimson_guard", "item_shivas_guard", "item_wind_waker"]
        }
    };
    let survival_final = raw_targets
        .iter()
        .find(|t| {
            SURVIVAL_ITEM_POOL.contains(&t.as_str())
                && !used.contains(t.as_str())
                && items_map.contains_key(t.as_str())
        })
        .cloned()
        .or_else(|| {
            survival_pool_for_profile
                .iter()
                .copied()
                .find(|id| !used.contains(*id) && items_map.contains_key(*id))
                .map(str::to_string)
        })
        .unwrap_or_else(|| "item_black_king_bar".to_string());
    used.insert(survival_final.clone());

    // 4. Pick Tempo slot (Spec §3.2.2)
    let tempo_candidates: &[(&str, Option<&str>)] = match profile {
        ArchetypeProfile::RangedPhysical => &[
            ("item_hurricane_pike", Some("item_dragon_lance")),
            ("item_mjollnir", Some("item_maelstrom")),
            ("item_greater_crit", Some("item_lesser_crit")),
            ("item_butterfly", None),
        ],
        ArchetypeProfile::MeleePhysical => &[
            ("item_mjollnir", Some("item_maelstrom")),
            ("item_bfury", None),
            ("item_blade_mail", None),
            ("item_silver_edge", Some("item_invis_sword")),
            ("item_desolator", None),
        ],
        ArchetypeProfile::SpellBurst => &[
            ("item_kaya_and_sange", Some("item_kaya")),
            ("item_yasha_and_kaya", Some("item_kaya")),
            ("item_ethereal_blade", Some("item_aether_lens")),
            ("item_bloodstone", Some("item_vanguard")),
        ],
        ArchetypeProfile::FrontlineTank => &[
            ("item_crimson_guard", Some("item_vanguard")),
            ("item_blade_mail", None),
            ("item_assault", None),
            ("item_shivas_guard", None),
        ],
        ArchetypeProfile::AuraSupport => &[
            ("item_glimmer_cape", None),
            ("item_force_staff", None),
            ("item_holy_locket", None),
            ("item_solar_crest", None),
        ],
    };

    // Prefer a tempo candidate that is already in raw_targets, else first available in tempo_candidates
    let (tempo_final, tempo_early) = tempo_candidates
        .iter()
        .find(|(f, _)| {
            raw_targets.iter().any(|t| t == *f)
                && !used.contains(*f)
                && items_map.contains_key(*f)
        })
        .or_else(|| {
            tempo_candidates
                .iter()
                .find(|(f, _)| !used.contains(*f) && items_map.contains_key(*f))
        })
        .map(|(f, e)| {
            (
                (*f).to_string(),
                e.filter(|eid| items_map.contains_key(*eid))
                    .map(str::to_string),
            )
        })
        .unwrap_or_else(|| ("item_dragon_lance".to_string(), None));
    used.insert(tempo_final.clone());

    // 5. Pick Core1 & Core2 from remaining raw_targets -> top_run_items -> profile fallbacks
    let core_fallbacks: &[&str] = match profile {
        ArchetypeProfile::RangedPhysical => &[
            "item_mjollnir",
            "item_greater_crit",
            "item_butterfly",
            "item_desolator",
            "item_bloodthorn",
            "item_monkey_king_bar",
        ],
        ArchetypeProfile::MeleePhysical => &[
            "item_greater_crit",
            "item_mjollnir",
            "item_desolator",
            "item_assault",
            "item_butterfly",
            "item_bloodthorn",
        ],
        ArchetypeProfile::SpellBurst => &[
            "item_octarine_core",
            "item_ethereal_blade",
            "item_ultimate_scepter",
            "item_refresher",
            "item_kaya_and_sange",
            "item_bloodthorn",
        ],
        ArchetypeProfile::FrontlineTank => &[
            "item_blade_mail",
            "item_assault",
            "item_octarine_core",
            "item_shivas_guard",
            "item_heart",
            "item_pipe",
        ],
        ArchetypeProfile::AuraSupport => &[
            "item_octarine_core",
            "item_holy_locket",
            "item_ultimate_scepter",
            "item_shivas_guard",
            "item_lotus_orb",
            "item_vladmir",
        ],
    };

    let mut pick_core = || -> String {
        for t in raw_targets {
            if !used.contains(t)
                && items_map.get(t).map(|d| !d.is_antique && d.cost >= 1400).unwrap_or(false)
            {
                used.insert(t.clone());
                return t.clone();
            }
        }
        for (t, _) in top_run_items {
            if !used.contains(t)
                && items_map.get(t).map(|d| !d.is_antique && d.cost >= 2000).unwrap_or(false)
            {
                used.insert(t.clone());
                return t.clone();
            }
        }
        for &fb in core_fallbacks {
            if !used.contains(fb) && items_map.contains_key(fb) {
                used.insert(fb.to_string());
                return fb.to_string();
            }
        }
        "item_octarine_core".to_string()
    };

    let core1_final = pick_core();
    let core2_final = pick_core();

    let slots = vec![
        BuildSlotSpec {
            role: BuildSlotRole::Boot,
            early_item: boot_early.filter(|e| items_map.contains_key(e) && e != &boot_final),
            final_item: boot_final,
            buy_priority: 1,
        },
        BuildSlotSpec {
            role: BuildSlotRole::Tempo,
            early_item: tempo_early.filter(|e| e != &tempo_final),
            final_item: tempo_final,
            buy_priority: 2,
        },
        BuildSlotSpec {
            role: BuildSlotRole::Core1,
            early_item: early_transition_for(&core1_final, items_map),
            final_item: core1_final,
            buy_priority: 3,
        },
        BuildSlotSpec {
            role: BuildSlotRole::Core2,
            early_item: early_transition_for(&core2_final, items_map),
            final_item: core2_final,
            buy_priority: 4,
        },
        BuildSlotSpec {
            role: BuildSlotRole::Antique,
            early_item: None,
            final_item: antique_final,
            buy_priority: 5,
        },
        BuildSlotSpec {
            role: BuildSlotRole::Survival,
            early_item: early_transition_for(&survival_final, items_map),
            final_item: survival_final,
            buy_priority: 6,
        },
    ];

    let mut consumables = Vec::new();
    if items_map.contains_key("item_aghanims_shard") {
        consumables.push(ConsumablePriority {
            item_id: "item_aghanims_shard".into(),
            min_round: 2,
            deal_priority: 82,
            short_reason: "限时 8 折 · 优先购买".into(),
        });
    }
    if matches!(
        profile,
        ArchetypeProfile::RangedPhysical | ArchetypeProfile::MeleePhysical
    ) && items_map.contains_key("item_moon_shard")
    {
        consumables.push(ConsumablePriority {
            item_id: "item_moon_shard".into(),
            min_round: 8,
            deal_priority: 76,
            short_reason: "后期补充攻速".into(),
        });
    }

    (slots, consumables)
}

fn parse_herolist_vdf(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.is_empty() {
            continue;
        }
        let tokens = extract_quoted_tokens(trimmed);
        if tokens.len() >= 2
            && tokens[0].starts_with("npc_dota_hero_")
            && tokens[1] != "0"
        {
            out.push(tokens[0].to_ascii_lowercase());
        }
    }
    out
}

/// Parse Valve VDF `ItemRequirements` blocks from `npc_items_custom.txt` / `items.txt`.
/// Maps target item_id (e.g. `item_bloodthorn`) to its first component list.
fn parse_item_requirements_vdf(content: &str) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    let mut depth = 0i32;
    let mut cur_recipe_target: Option<String> = None;
    let mut in_reqs = false;
    let mut reqs_depth = 0i32;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.is_empty() {
            continue;
        }
        let tokens = extract_quoted_tokens(trimmed);
        if depth == 1 && tokens.len() == 1 {
            if let Some(target) = tokens[0].strip_prefix("item_recipe_") {
                cur_recipe_target = Some(format!("item_{target}"));
            } else {
                cur_recipe_target = None;
            }
        } else if cur_recipe_target.is_some() && tokens.len() == 1 && tokens[0] == "ItemRequirements" {
            in_reqs = true;
            reqs_depth = depth + 1;
        } else if in_reqs && depth == reqs_depth && tokens.len() >= 2 {
            if let Some(ref target) = cur_recipe_target {
                if !out.contains_key(target) {
                    let comps: Vec<String> = tokens[1]
                        .split(';')
                        .map(|s| s.trim().trim_end_matches('*'))
                        .filter(|s| !s.is_empty() && !s.starts_with("item_recipe_"))
                        .map(|s| s.to_string())
                        .collect();
                    if !comps.is_empty() {
                        out.insert(target.clone(), comps);
                    }
                }
            }
        }

        for ch in trimmed.chars() {
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if in_reqs && depth < reqs_depth {
                    in_reqs = false;
                }
                if depth <= 1 {
                    cur_recipe_target = None;
                }
            }
        }
    }
    out
}

fn extract_quoted_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut in_q = false;
    let mut cur = String::new();
    for c in line.chars() {
        if c == '"' {
            if in_q {
                tokens.push(std::mem::take(&mut cur));
                in_q = false;
            } else {
                in_q = true;
            }
        } else if in_q {
            cur.push(c);
        }
    }
    tokens
}

fn fetch_cached_text(
    agent: &ureq::Agent,
    url: &str,
    cache_path: &Path,
    offline_only: bool,
) -> Result<String, String> {
    if cache_path.is_file() {
        return fs::read_to_string(cache_path).map_err(|e| e.to_string());
    }
    if offline_only {
        return Err(format!("Offline cache miss: {}", cache_path.display()));
    }
    let text = fetch_text_retry(agent, url)?;
    fs::write(cache_path, &text).map_err(|e| e.to_string())?;
    Ok(text)
}

fn fetch_cached_json(
    agent: &ureq::Agent,
    url: &str,
    cache_path: &Path,
    offline_only: bool,
) -> Result<Value, String> {
    let text = fetch_cached_text(agent, url, cache_path, offline_only)?;
    serde_json::from_str(&text)
        .map_err(|e| format!("Invalid JSON in {}: {e}", cache_path.display()))
}

fn fetch_text_retry(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut backoff = 1200u64;
    for attempt in 0..5 {
        match agent.get(url).call() {
            Ok(resp) => {
                return resp
                    .into_string()
                    .map_err(|e| format!("Read body failed for {url}: {e}"));
            }
            Err(e) => {
                eprintln!(
                    "  Retry {}/5 on {url}: {e} (sleep {}ms)",
                    attempt + 1,
                    backoff
                );
                std::thread::sleep(Duration::from_millis(backoff));
                backoff = (backoff * 2).min(15_000);
            }
        }
    }
    Err(format!("Failed to fetch {url} after 5 retries"))
}
