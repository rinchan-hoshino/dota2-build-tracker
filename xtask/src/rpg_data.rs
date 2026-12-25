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
    AffixDef, ArchetypePlan, RpgCatalog, RpgHeroEntry, RpgItemDef, SouvenirDef,
    RPG_CATALOG_SCHEMA_VERSION,
};
use fulcrum::core::rpg::copy_lint::lint_catalog;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use serde_json::Value;

use crate::rpg_zh::{
    classify_affix_short_tag, classify_souvenir_short_tag, format_affix_zh_name, lookup_hero_zh,
    lookup_item_zh, sanitize_short_tag, sanitize_visible_name, RPG_HEROES_ZH,
};

const GAMETRACKING_BASE: &str =
    "https://raw.githubusercontent.com/SteamDatabase/GameTracking-Dota2/master";
const MIDWAY_PLUS_BASE: &str =
    "https://raw.githubusercontent.com/umidsodikov/midway-of-madness-plus/main/data";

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
                    t2.insert(0, ant2);
                }

                let key1: Vec<String> = t1.iter().take(2).cloned().collect();
                let key2: Vec<String> = t2.iter().take(2).cloned().collect();

                let a1 = ArchetypePlan {
                    id: m.arch1_id.to_string(),
                    hero_id,
                    zh_name: m.arch1_zh.to_string(),
                    short_desc: m.arch1_desc.to_string(),
                    d5_winrate: (d5_winrate + 0.03).clamp(0.15, 0.95),
                    core_souvenirs: Vec::new(),
                    key_items: key1,
                    target_items: t1,
                    skill_order: m.arch1_skill_order.to_vec(),
                    skill_summary: m.arch1_skill_summary.to_string(),
                };
                let a2 = ArchetypePlan {
                    id: m.arch2_id.to_string(),
                    hero_id,
                    zh_name: m.arch2_zh.to_string(),
                    short_desc: m.arch2_desc.to_string(),
                    d5_winrate: d5_winrate.clamp(0.15, 0.95),
                    core_souvenirs: Vec::new(),
                    key_items: key2,
                    target_items: t2,
                    skill_order: m.arch2_skill_order.to_vec(),
                    skill_summary: m.arch2_skill_summary.to_string(),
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
                let targets: Vec<String> = top_run_items
                    .iter()
                    .take(4)
                    .map(|(iid, _)| iid.clone())
                    .collect();
                let a1 = ArchetypePlan {
                    id: aid,
                    hero_id,
                    zh_name: "主流输出流".to_string(),
                    short_desc: "稳健通关".to_string(),
                    d5_winrate,
                    core_souvenirs: Vec::new(),
                    key_items: targets.iter().take(2).cloned().collect(),
                    target_items: targets,
                    skill_order: vec![0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
                    skill_summary: "主 1 副 2 有大点大".to_string(),
                };
                (
                    sanitize_visible_name(npc.strip_prefix("npc_dota_hero_").unwrap_or(npc), "狂欢英雄"),
                    false,
                    vec!["增伤".to_string()],
                    [0.5, 0.7, 0.7, 0.5],
                    "难五稳过".to_string(),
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
            short_reason: sanitize_short_tag(&short_reason, "难五稳过"),
            archetype_ids: arch_ids,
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
            let zh_name = sanitize_visible_name(raw_zh, "狂欢纪念品");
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

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let catalog = RpgCatalog {
        schema_version: RPG_CATALOG_SCHEMA_VERSION,
        game_patch: "7.42a".to_string(),
        updated_at: format!("unix:{now_secs}"),
        attribution: "Rules & stats derived from SteamDatabase/GameTracking-Dota2 and umidsodikov/midway-of-madness-plus (MIT License, Copyright (c) 2026 Umid Sodikov)".to_string(),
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

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .user_agent("Fulcrum/0.1.0")
        .build();

    let mut entries: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut cdn_hits = 0usize;
    let mut synth_hits = 0usize;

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

    // 1. Items (BOTH standard Dota 2 items AND Dark Carnival antiques try Valve CDN first)
    for it in &catalog.items {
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

        let mut fetched: Option<Vec<u8>> = None;
        for short in &candidates {
            let cache_file = cache_dir.join(format!("item_{short}.jpg"));
            if let Ok(b) = fs::read(&cache_file) {
                fetched = Some(b);
                break;
            }
            // Also check legacy cache filename `{short}.jpg`
            let legacy_cache = cache_dir.join(format!("{short}.jpg"));
            if let Ok(b) = fs::read(&legacy_cache) {
                fetched = Some(b);
                break;
            }
            if !offline_only {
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

        let jpeg = if let Some(b) = fetched {
            cdn_hits += 1;
            b
        } else {
            synth_hits += 1;
            let kind = if it.is_antique { 1 } else { 0 };
            synthesize_forged_icon(it.icon_id, kind, quality)?
        };
        entries.push((it.icon_id, jpeg));
    }

    // 2. Souvenirs (try Valve CDN item/ability match if applicable, else unique bronze-gold forged rune)
    for s in &catalog.souvenirs {
        let mut fetched: Option<Vec<u8>> = None;
        if let Some(short) = s.souvenir_id.strip_prefix("item_dark_carnival_relic_") {
            let cache_file = cache_dir.join(format!("souv_{short}.jpg"));
            if let Ok(b) = fs::read(&cache_file) {
                fetched = Some(b);
            } else if !offline_only {
                let url = format!(
                    "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/items/{short}.png"
                );
                if let Ok(b) = fetch_and_encode_item_icon(&agent, &url, quality) {
                    let _ = fs::write(&cache_file, &b);
                    fetched = Some(b);
                }
            }
        }
        if let Some(b) = fetched {
            cdn_hits += 1;
            entries.push((s.icon_id, b));
        } else {
            synth_hits += 1;
            entries.push((s.icon_id, synthesize_forged_icon(s.icon_id, 2, quality)?));
        }
    }

    // 3. Affixes (fetch real Valve Dota 2 hero ability icons from abilities/{target_id}.png!)
    for a in &catalog.affixes {
        let mut fetched: Option<Vec<u8>> = None;
        if let Some(ability_id) = affix_ability_map.get(&a.affix_id) {
            let cache_file = cache_dir.join(format!("abil_{ability_id}.jpg"));
            if let Ok(b) = fs::read(&cache_file) {
                fetched = Some(b);
            } else if !offline_only {
                let url = format!(
                    "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/abilities/{ability_id}.png"
                );
                if let Ok(b) = fetch_and_encode_item_icon(&agent, &url, quality) {
                    let _ = fs::write(&cache_file, &b);
                    fetched = Some(b);
                }
            }
        }
        if let Some(b) = fetched {
            cdn_hits += 1;
            entries.push((a.icon_id, b));
        } else {
            synth_hits += 1;
            entries.push((a.icon_id, synthesize_forged_icon(a.icon_id, 3, quality)?));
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
        "Baked {} ({} icons: {} Steam CDN + {} forged emblems, {:.1} KB)",
        out_path.display(),
        entries.len(),
        cdn_hits,
        synth_hits,
        bin.len() as f64 / 1024.0
    );
    Ok(())
}

fn fetch_and_encode_item_icon(agent: &ureq::Agent, url: &str, quality: u8) -> Result<Vec<u8>, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut raw).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&raw).map_err(|e| e.to_string())?;
    let resized = img.resize_exact(48, 36, FilterType::Lanczos3).to_rgb8();
    let mut buf = Cursor::new(Vec::new());
    let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
    enc.encode_image(&DynamicImage::ImageRgb8(resized))
        .map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

/// Deterministic 48x36 forged-iron emblem JPEG for antiques/souvenirs/affixes.
/// Each `seed` produces a unique symmetric geometric rune within the forged-iron palette so
/// visual templates remain distinct for NCC matching while preserving visual cohesion.
fn synthesize_forged_icon(seed: u16, kind: u8, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (48u32, 36u32);
    let mut img = RgbaImage::new(w, h);
    let (bg, accent, secondary, border) = match kind {
        1 => ([18, 35, 27], [78, 168, 116], [46, 112, 78], [62, 142, 99]),   // Antique: emerald
        2 => ([34, 29, 20], [184, 151, 88], [130, 102, 56], [111, 90, 53]),  // Souvenir: bronze gold
        3 => ([27, 31, 39], [196, 156, 96], [118, 132, 158], [85, 72, 48]),  // Affix: slate bronze
        _ => ([19, 22, 28], [156, 150, 137], [96, 92, 84], [59, 49, 32]),    // Standard fallback
    };

    // Deterministic hash of seed to drive a 4x4 vertically-symmetric rune grid (16 unique bits)
    let mut hval = (seed as u32).wrapping_mul(0x9E37_79B1) ^ ((kind as u32) << 16);
    hval ^= hval >> 13;
    hval = hval.wrapping_mul(0x85EB_CA6B);
    hval ^= hval >> 16;

    // Slight deterministic tint modulation within forged-iron bounds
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
                // 8x6 symmetric rune cells (4x6 mirrored horizontally = 24 bits)
                let gx = (x - 8) / 4; // 0..8
                let gy = (y - 6) / 4; // 0..6
                let mx = if gx < 4 { gx } else { 7 - gx }; // 0..4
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
