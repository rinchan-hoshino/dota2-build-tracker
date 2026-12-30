use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use fulcrum::core::midway::data::{Archetype, MidwayDb};
use fulcrum::core::midway::models_sync::{sha256_hex, ALLOWED_MODEL_FILES};
use fulcrum::core::midway::mom::build::Ctx;
use fulcrum::core::midway::mom_engine::MomVisionEngine;
use fulcrum::core::midway::mom_place::Shot;
use fulcrum::core::midway::recommend::build_recommendation_board;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime};

fn default_models_src() -> PathBuf {
    std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("models"))
}

fn fixture_path(name: &str) -> PathBuf {
    let base = std::env::var("FULCRUM_VERIFY_FIXTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("target/verify_fixtures"));
    base.join(name)
}

const SHOP_4K_PNG: &str = "shop_4k.png";
const CRUMPY_4K_PNG: &str = "crumpy_4k.png";
const V026_SHOP_4K_PNG: &str = "v026_shop_4k.png";
const V026_RUBICK_4K_PNG: &str = "v026_rubick_4k.png";
const V026_CRUMPY_4K_PNG: &str = "v026_crumpy_4k.png";
const V029_TIMBER_OWNED_4K_PNG: &str = "v029_timber_owned_4k.png";
const V029_TIMBER_EUL_4K_PNG: &str = "v029_timber_eul_4k.png";
const V029_HEROPICK_REF_PNG: &str = "pregame-heropick-ref.png";
const V029_PERK_REF_PNG: &str = "pregame-perk-ref.png";
const V0212_ORACLE_SKILL_4K_PNG: &str = "v0212_oracle_skill_4k.png";

/// Deterministically pack `dist/midway-models-v1.zip` (fixed timestamp 2026-01-01 00:00:00,
/// sorted file order, deflate compression) and print its exact SHA-256.
pub fn cmd_build_models_pack(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut src_dir = default_models_src();
    let mut out_zip = repo_root.join("dist").join("midway-models-v1.zip");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--src" => {
                if let Some(p) = args.get(i + 1) {
                    src_dir = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--out" => {
                if let Some(p) = args.get(i + 1) {
                    out_zip = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            other => return Err(format!("Unknown build-models-pack arg: {other}")),
        }
        i += 1;
    }

    if let Some(parent) = out_zip.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }

    let mut sorted_files = ALLOWED_MODEL_FILES.to_vec();
    sorted_files.sort();

    let fixed_dt = DateTime::from_date_and_time(2026, 1, 1, 0, 0, 0)
        .map_err(|e| format!("fixed datetime: {e}"))?;
    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
        .last_modified_time(fixed_dt)
        .unix_permissions(0o644);

    let mut zip_buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut zip_buf);
        for name in &sorted_files {
            let p = src_dir.join(name);
            let data = fs::read(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
            zw.start_file(*name, opts)
                .map_err(|e| format!("zip start {name}: {e}"))?;
            zw.write_all(&data)
                .map_err(|e| format!("zip write {name}: {e}"))?;
        }
        zw.finish().map_err(|e| format!("zip finish: {e}"))?;
    }

    let bytes = zip_buf.into_inner();
    let sha = sha256_hex(&bytes);
    fs::write(&out_zip, &bytes).map_err(|e| format!("write {}: {e}", out_zip.display()))?;
    println!(
        "Built deterministic models pack: {}\n  Size: {:.2} MB ({} bytes)\n  SHA-256: {}",
        out_zip.display(),
        bytes.len() as f64 / (1024.0 * 1024.0),
        bytes.len(),
        sha
    );
    Ok(())
}

fn load_png_as_shot(path: &Path) -> Result<Shot, String> {
    let img = image::open(path)
        .map_err(|e| format!("open {}: {e}", path.display()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    Ok(Shot::from_rgba_scaled(w, h, img.as_raw(), 0))
}

/// Profile pure in-memory single-frame latency across all sub-stages in `--release` mode.
pub fn cmd_bench_frame(_repo_root: &Path, args: &[String]) -> Result<(), String> {
    let models_dir = default_models_src();
    let t0 = Instant::now();
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;
    println!("Models loaded & warmed in {:.1}ms", t0.elapsed().as_secs_f64() * 1000.0);

    let targets: Vec<(String, PathBuf, &str, bool)> = if args.is_empty() {
        vec![
            ("v029_timber_eul_4k".into(), fixture_path(V029_TIMBER_EUL_4K_PNG), "npc_dota_hero_shredder", false),
            ("hoodwink_4k".into(), fixture_path("v031_hoodwink_4k.png"), "npc_dota_hero_hoodwink", false),
            ("oracle_skill_4k".into(), fixture_path(V0212_ORACLE_SKILL_4K_PNG), "npc_dota_hero_oracle", true),
        ]
    } else {
        args.iter()
            .map(|p| (p.clone(), PathBuf::from(p), "npc_dota_hero_hoodwink", true))
            .collect()
    };

    for (label, path, hero, scan_plus) in targets {
        if !path.exists() {
            println!("[{label}] skipped (fixture not found: {})", path.display());
            continue;
        }
        let shot = load_png_as_shot(&path)?;
        let ctx = Ctx {
            hero: hero.to_string(),
            diff: 5,
            round: 7,
            gold: 2000,
            factor: 1.0,
            cap: 9,
            ..Default::default()
        };
        // Cold pass (new shop text, OCR rec cache miss) + warm pass (steady-state OCR rec cache hit)
        let r1 = engine.profile_shot_breakdown(&shot, &ctx, 1.0, scan_plus)?;
        let r2 = engine.profile_shot_breakdown(&shot, &ctx, 1.0, scan_plus)?;
        println!("[{label}] ({}x{})", shot.w, shot.h);
        println!("  pass1 (cold rec): {r1}");
        println!("  pass2 (warm rec): {r2}");
    }
    Ok(())
}

/// Hard verification gate on the owner's two actual 4K Chinese Dota 2 screenshots:
/// 1) 4K Chinese Shop PNG (`1586639284524290170/input/0-image.png`)
/// 2) 4K Chinese Crumpy Souvenir PNG (`1586638717731479665/input/0-image.png`)
pub fn cmd_verify_real_4k(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_src());
    let mut shop_path = fixture_path(SHOP_4K_PNG);
    let mut crumpy_path = fixture_path(CRUMPY_4K_PNG);

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--models" => {
                if let Some(p) = args.get(i + 1) {
                    models_dir = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--shop" => {
                if let Some(p) = args.get(i + 1) {
                    shop_path = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--crumpy" => {
                if let Some(p) = args.get(i + 1) {
                    crumpy_path = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            other => return Err(format!("Unknown verify-real-4k arg: {other}")),
        }
        i += 1;
    }

    println!("Loading PP-OCRv6 models from {} ...", models_dir.display());
    let t0 = Instant::now();
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;
    println!("Models ready in {:.0}ms", t0.elapsed().as_secs_f64() * 1000.0);

    let db_bytes = fs::read(repo_root.join("assets").join("midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&db_bytes)?;

    // ---- 1. Real 4K Chinese Shop PNG ----
    println!("\n[1/9] Verifying 4K Chinese Shop PNG: {}", shop_path.display());
    let shop_shot = load_png_as_shot(&shop_path)?;
    let t_shop = Instant::now();
    let shop_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 1,
        round: 2,
        bag: vec![],
        gold: 947,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let shop_res = engine.analyze_shot(&shop_shot, &shop_ctx, 1.0)?;
    let shop_ms = t_shop.elapsed().as_secs_f64() * 1000.0;

    let col_ids: Vec<&str> = shop_res.shop.cols.iter().map(|c| c.id.as_str()).collect();
    let offer_summary: Vec<String> = shop_res
        .shop
        .offers
        .iter()
        .map(|o| format!("{} (lto={}, price={}, tier={})", o.id, o.lto, o.price, o.tier))
        .collect();
    println!(
        "  Shop ({:.0}ms): open={}, unread={}, in_combat={}, gold={:?}, cols={:?}, offers={:?}, souvs={:?}",
        shop_ms,
        shop_res.shop.open,
        shop_res.shop.unread,
        shop_res.in_combat,
        shop_res.shop.gold,
        col_ids,
        offer_summary,
        shop_res.souvenirs
    );

    if !shop_res.shop.open {
        return Err("FAIL: 4K shop PNG did not detect shop.open == true".into());
    }
    if shop_res.shop.unread != 0 {
        return Err(format!(
            "FAIL: 4K shop PNG had unread={} (expected 0)",
            shop_res.shop.unread
        ));
    }
    if shop_res.in_combat {
        return Err("FAIL: 4K shop PNG falsely evaluated in_combat == true".into());
    }
    if shop_res.shop.gold != Some(947) {
        return Err(format!(
            "FAIL: 4K shop PNG gold={:?} (expected Some(947))",
            shop_res.shop.gold
        ));
    }
    for expected_col in [
        "item_power_treads",
        "item_mask_of_madness",
        "item_desolator",
    ] {
        if !col_ids.contains(&expected_col) {
            return Err(format!(
                "FAIL: 4K shop PNG missing expected column {expected_col} (got {col_ids:?})"
            ));
        }
    }
    if !shop_res
        .shop
        .offers
        .iter()
        .any(|o| o.lto && o.id == "item_bracer")
    {
        return Err(format!(
            "FAIL: 4K shop PNG missing limited-time offer item_bracer (got {offer_summary:?})"
        ));
    }
    if !shop_res
        .shop
        .offers
        .iter()
        .any(|o| !o.lto && o.id.contains("ghostship"))
    {
        return Err(format!(
            "FAIL: 4K shop PNG missing Ghostship standalone augment (got {offer_summary:?})"
        ));
    }
    if shop_res.souvenirs.is_empty() {
        return Err("FAIL: 4K shop PNG failed to read bottom-right owned souvenir".into());
    }
    // Check OverlayScene output on Physical Kunkka:
    // 1) v0.2.8 Star-only contract: 0 stars => no_starred_targets == true and 0 target/part boxes.
    let empty_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let empty_overlay =
        engine.build_overlay_scene(&shop_res, &db, &empty_board, &[], 947, true, 0, None);
    if !empty_overlay.no_starred_targets {
        return Err("FAIL: 4K shop OverlayScene with 0 stars did not set no_starred_targets == true".into());
    }
    let empty_target_boxes = empty_overlay
        .boxes
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                fulcrum::core::midway::shop::HighlightKind::PrimaryBuy
                    | fulcrum::core::midway::shop::HighlightKind::KitOption
                    | fulcrum::core::midway::shop::HighlightKind::SuggestPin
            )
        })
        .count();
    if empty_target_boxes != 0 {
        return Err(format!(
            "FAIL: 4K shop OverlayScene with 0 stars produced {empty_target_boxes} target/part boxes (expected 0)"
        ));
    }

    // 2) Starring item_desolator => no_starred_targets == false and desolator column/parts highlight.
    let starred: HashSet<String> = ["item_desolator".to_string()].into_iter().collect();
    let board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &[],
        &starred,
        &HashSet::new(),
        &HashMap::new(),
    );
    let overlay = engine.build_overlay_scene(&shop_res, &db, &board, &[], 947, true, 0, None);
    if overlay.no_starred_targets {
        return Err("FAIL: 4K shop OverlayScene with starred desolator falsely set no_starred_targets == true".into());
    }
    if overlay.occluded_hint {
        return Err("FAIL: 4K shop OverlayScene falsely set occluded_hint == true".into());
    }
    if overlay.boxes.is_empty() {
        return Err("FAIL: 4K shop OverlayScene produced 0 highlight boxes".into());
    }
    for b in &overlay.boxes {
        if b.rect.w <= 0.0 || b.rect.h <= 0.0 || b.rect.x < 0.0 || b.rect.y < 0.0 {
            return Err(format!("FAIL: invalid overlay box rect: {:?}", b.rect));
        }
    }
    println!(
        "  OverlayScene PASS: {} highlight boxes, occluded_hint=false, show_reroll_hint={}",
        overlay.boxes.len(),
        overlay.show_reroll_hint
    );

    // ---- 2. Real 4K Chinese Crumpy Souvenir PNG ----
    println!(
        "\n[2/9] Verifying 4K Chinese Crumpy PNG: {}",
        crumpy_path.display()
    );
    let crumpy_shot = load_png_as_shot(&crumpy_path)?;
    let t_crumpy = Instant::now();
    let crumpy_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 1,
        round: 1,
        bag: vec![],
        gold: 0,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let crumpy_res = engine.analyze_shot(&crumpy_shot, &crumpy_ctx, 1.0)?;
    let crumpy_ms = t_crumpy.elapsed().as_secs_f64() * 1000.0;

    if crumpy_res.in_combat {
        return Err("FAIL: 4K Crumpy PNG falsely evaluated in_combat == true".into());
    }
    let Some(reward) = &crumpy_res.reward else {
        return Err("FAIL: 4K Crumpy PNG returned reward == None".into());
    };
    println!(
        "  Crumpy ({:.0}ms): npc={} ({}), in_combat={}, pick_idx={:?}, skip={}",
        crumpy_ms, reward.npc_en, reward.npc_zh, crumpy_res.in_combat, reward.pick_idx, reward.skip
    );
    for (idx, c) in reward.cards.iter().enumerate() {
        println!(
            "    card[{idx}]: {} ({}) @ ({:.3}, {:.3}) delta={:+.2}% reason={:?}",
            c.name_zh, c.id, c.x, c.y, c.win_delta, c.reason
        );
    }

    if reward.npc_en != "Crumpy" {
        return Err(format!(
            "FAIL: expected Crumpy, got {}",
            reward.npc_en
        ));
    }
    if reward.cards.len() != 3 {
        return Err(format!(
            "FAIL: expected 3 Crumpy cards, got {}",
            reward.cards.len()
        ));
    }
    let best_idx = reward
        .pick_idx
        .ok_or_else(|| "FAIL: Crumpy pick_idx was None".to_string())?;
    let best_card = &reward.cards[best_idx];
    if best_card.win_delta <= 0.0 {
        return Err(format!(
            "FAIL: Crumpy best card {} has non-positive win_delta {:.2}",
            best_card.name_zh, best_card.win_delta
        ));
    }
    for c in &reward.cards {
        if !(0.1..=0.9).contains(&c.x) || !(0.1..=0.9).contains(&c.y) {
            return Err(format!(
                "FAIL: Crumpy card {} has out-of-range coords ({}, {})",
                c.name_zh, c.x, c.y
            ));
        }
    }

    // ---- 3. Real 4K v0.2.6 Shop PNG (Kunkka Lv6, 1,197g, purchased greyed-out LTO Bracer) ----
    println!("\n[3/9] Verifying v0.2.6 4K Shop PNG: {V026_SHOP_4K_PNG}");
    let v026_shop_shot = load_png_as_shot(&fixture_path(V026_SHOP_4K_PNG))?;
    let v026_bag = vec![
        "item_phase_boots".to_string(),
        "item_void_stone".to_string(),
        "item_ring_of_health".to_string(),
        "item_bracer".to_string(),
        "item_magic_wand".to_string(),
    ];
    let v026_shop_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 4,
        bag: v026_bag.clone(),
        gold: 1197,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_v026_shop = Instant::now();
    let v026_shop_res = engine.analyze_shot(&v026_shop_shot, &v026_shop_ctx, 1.0)?;
    let v026_shop_ms = t_v026_shop.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  v0.2.6 Shop ({:.0}ms): open={}, unread={}, gold={:?}, offers={:?}, souvs={:?}",
        v026_shop_ms,
        v026_shop_res.shop.open,
        v026_shop_res.shop.unread,
        v026_shop_res.shop.gold,
        v026_shop_res.shop.offers.iter().map(|o| (&o.id, o.lto)).collect::<Vec<_>>(),
        v026_shop_res.souvenirs
    );
    if !v026_shop_res.shop.open || v026_shop_res.shop.unread != 0 {
        return Err("FAIL: v0.2.6 4K Shop PNG must open with unread == 0".into());
    }
    if v026_shop_res.shop.gold != Some(1197) {
        return Err(format!(
            "FAIL: v0.2.6 4K Shop OCR gold={:?} (expected Some(1197))",
            v026_shop_res.shop.gold
        ));
    }
    if v026_shop_res.shop.offers.iter().any(|o| o.lto && o.id == "item_bracer") {
        return Err("FAIL: purchased greyed-out LTO item_bracer must be filtered out".into());
    }
    // 3a. Verify v0.2.8 0-star discipline: zero starred targets -> ZERO TargetFinished/TargetPart highlights & no_starred_targets == true
    let v026_board_empty = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &v026_bag,
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let v026_overlay_empty = engine.build_overlay_scene(
        &v026_shop_res,
        &db,
        &v026_board_empty,
        &v026_bag,
        1197,
        true,
        0,
        None,
    );
    if !v026_overlay_empty.no_starred_targets {
        return Err("FAIL: 0-star shop scene must set no_starred_targets == true".into());
    }
    let unstarred_part_or_target = v026_overlay_empty
        .boxes
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                fulcrum::core::midway::shop::HighlightKind::PrimaryBuy
                    | fulcrum::core::midway::shop::HighlightKind::KitOption
                    | fulcrum::core::midway::shop::HighlightKind::SuggestPin
            )
        })
        .count();
    if unstarred_part_or_target != 0 {
        return Err(format!(
            "FAIL: 0-star shop scene must highlight ZERO target/part/pin boxes (got {unstarred_part_or_target})"
        ));
    }

    // 3b. With starred targets from Kunkka's core board -> shop highlights >= 2 affordable parts & no_starred_targets == false
    let starred_kunkka: HashSet<String> = v026_board_empty
        .core
        .iter()
        .take(5)
        .map(|r| r.item_id.clone())
        .collect();
    let v026_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &v026_bag,
        &starred_kunkka,
        &HashSet::new(),
        &HashMap::new(),
    );
    let v026_overlay =
        engine.build_overlay_scene(&v026_shop_res, &db, &v026_board, &v026_bag, 1197, true, 0, None);
    if v026_overlay.no_starred_targets {
        return Err("FAIL: starred shop scene must clear no_starred_targets".into());
    }
    let part_green_count = v026_overlay
        .boxes
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                fulcrum::core::midway::shop::HighlightKind::PrimaryBuy
                    | fulcrum::core::midway::shop::HighlightKind::KitOption
            )
        })
        .count();
    if part_green_count < 2 {
        return Err(format!(
            "FAIL: v0.2.6 4K Shop with 1197g and starred targets should highlight >=2 affordable parts (got {part_green_count})"
        ));
    }

    // ---- 4. Real 4K v0.2.6 Rubick Visitor PNG (Kunkka Lv3, 893g) ----
    println!("\n[4/9] Verifying v0.2.6 4K Rubick PNG: {V026_RUBICK_4K_PNG}");
    let v026_rubick_shot = load_png_as_shot(&fixture_path(V026_RUBICK_4K_PNG))?;
    let v026_rubick_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 2,
        bag: vec![],
        gold: 893,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_rubick = Instant::now();
    let v026_rubick_res = engine.analyze_shot(&v026_rubick_shot, &v026_rubick_ctx, 1.0)?;
    let rubick_ms = t_rubick.elapsed().as_secs_f64() * 1000.0;
    let rubick_rw = v026_rubick_res
        .reward
        .as_ref()
        .ok_or_else(|| "FAIL: v0.2.6 Rubick PNG returned reward == None".to_string())?;
    println!(
        "  v0.2.6 Rubick ({:.0}ms): npc={}, pick_idx={:?}, skip={}, cards={:?}",
        rubick_ms,
        rubick_rw.npc_en,
        rubick_rw.pick_idx,
        rubick_rw.skip,
        rubick_rw
            .cards
            .iter()
            .map(|c| (&c.name_zh, c.win_delta, &c.reason))
            .collect::<Vec<_>>()
    );
    if rubick_rw.npc_en != "Rubick" {
        return Err(format!("FAIL: expected Rubick, got {}", rubick_rw.npc_en));
    }
    for c in &rubick_rw.cards {
        if matches!(
            c.reason,
            fulcrum::core::midway::mom_engine::RewardReasonTag::InsufficientGold
        ) {
            return Err(format!("FAIL: Rubick 893g reported InsufficientGold on {}", c.name_zh));
        }
    }

    // ---- 5. Real 4K v0.2.6 Crumpy PNG (Kunkka Lv7, 1,827g, owned bottom-right souvenir) ----
    println!("\n[5/9] Verifying v0.2.6 4K Crumpy PNG: {V026_CRUMPY_4K_PNG}");
    let v026_crumpy_shot = load_png_as_shot(&fixture_path(V026_CRUMPY_4K_PNG))?;
    let v026_crumpy_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 5,
        bag: vec![],
        gold: 1827,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_crumpy2 = Instant::now();
    let v026_crumpy_res = engine.analyze_shot(&v026_crumpy_shot, &v026_crumpy_ctx, 1.0)?;
    let crumpy2_ms = t_crumpy2.elapsed().as_secs_f64() * 1000.0;
    let crumpy2_rw = v026_crumpy_res
        .reward
        .as_ref()
        .ok_or_else(|| "FAIL: v0.2.6 Crumpy PNG returned reward == None".to_string())?;
    println!(
        "  v0.2.6 Crumpy ({:.0}ms): npc={}, souvs={:?}, pick_idx={:?}, skip={}",
        crumpy2_ms, crumpy2_rw.npc_en, v026_crumpy_res.souvenirs, crumpy2_rw.pick_idx, crumpy2_rw.skip
    );
    for (idx, c) in crumpy2_rw.cards.iter().enumerate() {
        println!(
            "    card[{idx}]: {} ({}) @ ({:.3}, {:.3}) delta={:+.2}% reason={:?}",
            c.name_zh, c.id, c.x, c.y, c.win_delta, c.reason
        );
    }
    if v026_crumpy_res.souvenirs.is_empty() {
        return Err("FAIL: v0.2.6 Crumpy PNG failed to recognize bottom-right souvenir".into());
    }
    if crumpy2_rw.skip {
        return Err("FAIL: v0.2.6 Crumpy mandatory pick must NOT set skip=true".into());
    }
    if crumpy2_rw.cards.iter().any(|c| {
        matches!(
            c.reason,
            fulcrum::core::midway::mom_engine::RewardReasonTag::MissingSouvenir
        )
    }) {
        return Err("FAIL: v0.2.6 Crumpy Souvenir Augment still falsely says MissingSouvenir".into());
    }

    // ---- 6. Real 4K v0.2.9 Timbersaw Owned Wizard Hat PNG (zero HighValueAugment / zero SuggestPin on owned part) ----
    println!("\n[6/9] Verifying v0.2.9 4K Timbersaw Owned-Part PNG: {V029_TIMBER_OWNED_4K_PNG}");
    let timber_owned_shot = load_png_as_shot(&fixture_path(V029_TIMBER_OWNED_4K_PNG))?;
    let timber_owned_bag = vec!["item_tiara_of_selemene".to_string()];
    let timber_owned_ctx = Ctx {
        hero: "npc_dota_hero_shredder".to_string(),
        diff: 6,
        round: 3,
        bag: timber_owned_bag.clone(),
        gold: 4135,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_timber1 = Instant::now();
    let timber_owned_res = engine.analyze_shot(&timber_owned_shot, &timber_owned_ctx, 1.0)?;
    let timber1_ms = t_timber1.elapsed().as_secs_f64() * 1000.0;
    let timber1_cols: Vec<(&str, i32, usize)> = timber_owned_res
        .shop
        .cols
        .iter()
        .map(|c| (c.id.as_str(), c.total, c.parts.len()))
        .collect();
    println!(
        "  Timbersaw Owned ({:.0}ms): open={}, unread={}, gold={:?}, cols={:?}, offers={:?}",
        timber1_ms,
        timber_owned_res.shop.open,
        timber_owned_res.shop.unread,
        timber_owned_res.shop.gold,
        timber1_cols,
        timber_owned_res
            .shop
            .offers
            .iter()
            .map(|o| (&o.id, o.lto, o.price))
            .collect::<Vec<_>>()
    );
    for col in &timber_owned_res.shop.cols {
        for p in &col.parts {
            if p.owned || p.aug.is_some() {
                println!(
                    "    col={} part={} owned={} price={} aug={:?}",
                    col.id, p.id, p.owned, p.price, p.aug
                );
            }
        }
    }
    if !timber_owned_res.shop.open || timber_owned_res.shop.unread != 0 {
        return Err(format!(
            "FAIL: Timbersaw Owned 4K PNG must open with unread == 0 (open={}, unread={})",
            timber_owned_res.shop.open, timber_owned_res.shop.unread
        ));
    }
    let timber1_stars: HashSet<String> = ["item_wind_waker".to_string()].into_iter().collect();
    let timber1_board = build_recommendation_board(
        &db,
        "npc_dota_hero_shredder",
        Archetype::Magic,
        &timber_owned_bag,
        &timber1_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let timber1_overlay = engine.build_overlay_scene(
        &timber_owned_res,
        &db,
        &timber1_board,
        &timber_owned_bag,
        4135,
        true,
        0,
        None,
    );
    println!("  Timbersaw Owned overlay boxes: {:?}", timber1_overlay.boxes);
    // Ensure NO HighValueAugment or SuggestPin box is emitted on any owned part!
    for col in &timber_owned_res.shop.cols {
        for p in &col.parts {
            if p.owned {
                let bad = timber1_overlay.boxes.iter().any(|b| {
                    matches!(
                        b.kind,
                        fulcrum::core::midway::shop::HighlightKind::CoreAugment
                            | fulcrum::core::midway::shop::HighlightKind::SuggestPin
                    ) && (b.rect.x + b.rect.w * 0.5 - col.x as f32).abs() < 0.08
                        && (b.rect.y - p.y as f32).abs() < 0.12
                });
                if bad {
                    return Err(format!(
                        "FAIL: owned part {} in col {} falsely emitted HighValueAugment/SuggestPin",
                        p.id, col.id
                    ));
                }
            }
        }
    }

    // ---- 7. Real 4K v0.2.9 Timbersaw 7g Wind Waker -> Eul's Scepter (item_cyclone) Col-2 SuggestPin ----
    println!("\n[7/9] Verifying v0.2.9 4K Timbersaw 7g Eul's PNG: {V029_TIMBER_EUL_4K_PNG}");
    let timber_eul_shot = load_png_as_shot(&fixture_path(V029_TIMBER_EUL_4K_PNG))?;
    let timber_eul_ctx = Ctx {
        hero: "npc_dota_hero_shredder".to_string(),
        diff: 6,
        round: 6,
        bag: vec![],
        gold: 7,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_timber2 = Instant::now();
    let timber_eul_res = engine.analyze_shot(&timber_eul_shot, &timber_eul_ctx, 1.0)?;
    let timber2_ms = t_timber2.elapsed().as_secs_f64() * 1000.0;
    let timber2_cols: Vec<(&str, i32, Option<bool>)> = timber_eul_res
        .shop
        .cols
        .iter()
        .map(|c| (c.id.as_str(), c.total, c.pinned))
        .collect();
    println!(
        "  Timbersaw 7g Eul's ({:.0}ms): open={}, unread={}, gold={:?}, cols={:?}, offers={:?}",
        timber2_ms,
        timber_eul_res.shop.open,
        timber_eul_res.shop.unread,
        timber_eul_res.shop.gold,
        timber2_cols,
        timber_eul_res
            .shop
            .offers
            .iter()
            .map(|o| (&o.id, o.lto, o.price))
            .collect::<Vec<_>>()
    );
    if !timber_eul_res.shop.open || timber_eul_res.shop.unread != 0 {
        return Err(format!(
            "FAIL: Timbersaw 7g Eul's 4K PNG must open with unread == 0 (open={}, unread={})",
            timber_eul_res.shop.open, timber_eul_res.shop.unread
        ));
    }
    let eul_col = timber_eul_res
        .shop
        .cols
        .iter()
        .find(|c| c.id == "item_cyclone")
        .ok_or_else(|| {
            format!(
                "FAIL: Timbersaw 7g Eul's 4K PNG did not recognize item_cyclone (EUL的神圣法杖)! cols={timber2_cols:?}"
            )
        })?;
    if eul_col.pinned != Some(true) {
        return Err(format!(
            "FAIL: Timbersaw 7g Eul's 4K PNG must detect pinned=Some(true) on item_cyclone via scan_shop_pins! cols={timber2_cols:?}"
        ));
    }
    let eul_stars: HashSet<String> = ["item_wind_waker".to_string()].into_iter().collect();
    let eul_board = build_recommendation_board(
        &db,
        "npc_dota_hero_shredder",
        Archetype::Magic,
        &[],
        &eul_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    // 7a. On the real screenshot where Eul's is ALREADY pinned, Wind Waker starred -> 0 duplicate SuggestPin & 0 false SuggestUnpin!
    let eul_overlay_pinned =
        engine.build_overlay_scene(&timber_eul_res, &db, &eul_board, &[], 7, true, 0, None);
    println!("  Timbersaw 7g Eul's (real pinned) overlay boxes: {:?}", eul_overlay_pinned.boxes);
    if eul_overlay_pinned
        .boxes
        .iter()
        .any(|b| b.kind == fulcrum::core::midway::shop::HighlightKind::SuggestUnpin)
    {
        return Err(format!(
            "FAIL: Timbersaw 7g Eul's (pinned & needed for Wind Waker) must NEVER emit SuggestUnpin; got: {:?}",
            eul_overlay_pinned.boxes
        ));
    }
    // 7b. If Eul's were unpinned, it MUST emit SuggestPin '锁定此列' / '合→风之杖'!
    let mut timber_eul_unpinned = timber_eul_res.clone();
    for c in &mut timber_eul_unpinned.shop.cols {
        if c.id == "item_cyclone" {
            c.pinned = Some(false);
        }
    }
    let eul_overlay =
        engine.build_overlay_scene(&timber_eul_unpinned, &db, &eul_board, &[], 7, true, 0, None);
    let has_eul_pin = eul_overlay.boxes.iter().any(|b| {
        b.kind == fulcrum::core::midway::shop::HighlightKind::SuggestPin
            && b.tag == fulcrum::core::midway::shop::OverlayTag::Pin
    });
    if !has_eul_pin {
        return Err(format!(
            "FAIL: Timbersaw 7g Eul's (unpinned) overlay missing SuggestPin/Pin; got: {:?}",
            eul_overlay.boxes
        ));
    }
    // 7c. On the real pinned screenshot with Wind Waker already owned in bag -> MUST emit SuggestUnpin!
    let eul_owned_bag = vec!["item_wind_waker".to_string()];
    let eul_owned_board = build_recommendation_board(
        &db,
        "npc_dota_hero_shredder",
        Archetype::Magic,
        &eul_owned_bag,
        &eul_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let eul_unpin_overlay = engine.build_overlay_scene(
        &timber_eul_res,
        &db,
        &eul_owned_board,
        &eul_owned_bag,
        7,
        true,
        0,
        None,
    );
    if !eul_unpin_overlay.boxes.iter().any(|b| {
        b.kind == fulcrum::core::midway::shop::HighlightKind::SuggestUnpin
            && b.tag == fulcrum::core::midway::shop::OverlayTag::Unpin
    }) {
        return Err(format!(
            "FAIL: Timbersaw 7g Eul's (real pinned, Wind Waker owned) must emit SuggestUnpin/Unpin; got: {:?}",
            eul_unpin_overlay.boxes
        ));
    }

    // ---- 8. Pre-Game 31-Hero Pick Grid Real 4K Capture ----
    println!("\n[8/9] Verifying Pre-Game Hero Pick Grid PNG: {V029_HEROPICK_REF_PNG}");
    let pick_shot = load_png_as_shot(&fixture_path(V029_HEROPICK_REF_PNG))?;
    let pick_ctx = Ctx::default();
    let t_pick = Instant::now();
    let pick_res = engine.analyze_shot(&pick_shot, &pick_ctx, 1.0)?;
    let pick_ms = t_pick.elapsed().as_secs_f64() * 1000.0;
    let pick_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let pick_overlay =
        engine.build_overlay_scene(&pick_res, &db, &pick_board, &[], 0, false, 0, None);
    let pick_grid = pick_overlay
        .hero_pick_grid
        .as_ref()
        .ok_or_else(|| "FAIL: pregame-heropick-ref.png did not produce hero_pick_grid".to_string())?;
    println!(
        "  HeroPick ({:.0}ms): available={}, locked={}, picked={}, badges={:?}",
        pick_ms,
        pick_grid.available_count,
        pick_grid.locked_count,
        pick_grid.picked_count,
        pick_grid
            .badges
            .iter()
            .map(|b| (&b.hero_npc, &b.badge_text))
            .collect::<Vec<_>>()
    );
    if pick_grid.locked_count == 0 {
        return Err("FAIL: pregame-heropick-ref.png expected locked_count > 0".into());
    }
    if pick_grid.badges.is_empty() {
        return Err("FAIL: pregame-heropick-ref.png expected >= 1 recommended hero badge".into());
    }
    // Verify ZERO locked or picked heroes appear in badges
    let pick_place = fulcrum::core::midway::mom_place::Place::of(
        fulcrum::core::midway::mom_place::PixelRect::new(0, 0, pick_shot.w, pick_shot.h),
    );
    for badge in &pick_grid.badges {
        let (status, sat, white) =
            fulcrum::core::midway::pregame::classify_hero_pick_slot(&pick_shot, badge.rect);
        if status != fulcrum::core::midway::pregame::HeroSlotAvailability::Available {
            return Err(format!(
                "FAIL: recommended hero {} is {:?} (sat={sat:.3}, white={white:.3})",
                badge.hero_npc, status
            ));
        }
        let _ = &pick_place;
    }

    // ---- 9. Pre-Game 8×8 Strange Exchange Upgrade Tree Real Capture ----
    println!("\n[9/9] Verifying Pre-Game 8×8 Perk Tree PNG: {V029_PERK_REF_PNG}");
    let perk_raw = image::open(fixture_path(V029_PERK_REF_PNG))
        .map_err(|e| format!("open {V029_PERK_REF_PNG}: {e}"))?
        .to_rgba8();
    // `pregame-perk-ref.png` is a 1600×1814 vertical stack of two 1600×900 16:9 captures
    // (top = locked hero screen, bottom = 8×8 Strange Exchange modal). Crop the bottom 16:9 frame.
    let perk_frame = if perk_raw.height() > perk_raw.width() {
        let frame_h = (perk_raw.width() * 9 / 16).min(perk_raw.height());
        let y0 = perk_raw.height() - frame_h;
        image::imageops::crop_imm(&perk_raw, 0, y0, perk_raw.width(), frame_h).to_image()
    } else {
        perk_raw
    };
    let perk_shot = Shot::from_rgba_scaled(
        perk_frame.width(),
        perk_frame.height(),
        perk_frame.as_raw(),
        0,
    );
    let t_perk = Instant::now();
    let perk_res = engine.analyze_shot(&perk_shot, &pick_ctx, 1.0)?;
    let perk_ms = t_perk.elapsed().as_secs_f64() * 1000.0;
    let perk_overlay =
        engine.build_overlay_scene(&perk_res, &db, &pick_board, &[], 0, false, 0, None);
    let perk_tree = perk_overlay
        .perk_tree
        .as_ref()
        .ok_or_else(|| "FAIL: pregame-perk-ref.png did not produce perk_tree".to_string())?;
    println!(
        "  PerkTree ({:.0}ms): available={}, total={:?}, spent={}, lit={:?}, steps={}",
        perk_ms,
        perk_tree.available_points,
        perk_tree.total_points,
        perk_tree.spent_points,
        perk_tree.lit_per_row,
        perk_tree.steps.len()
    );
    if perk_tree.available_points != 27 {
        return Err(format!(
            "FAIL: pregame-perk-ref.png expected available_points == 27, got {}",
            perk_tree.available_points
        ));
    }
    let mut sim_lit = perk_tree.lit_per_row;
    let mut total_step_cost = 0i32;
    for st in &perk_tree.steps {
        if st.col != sim_lit[st.row as usize] {
            return Err(format!(
                "FAIL: perk step {:?} violates prerequisite chain (expected col {})",
                st, sim_lit[st.row as usize]
            ));
        }
        sim_lit[st.row as usize] += 1;
        total_step_cost += st.cost as i32;
    }
    if total_step_cost > 27 || total_step_cost < 25 {
        return Err(format!(
            "FAIL: perk step cost {total_step_cost} out of expected 25..=27 budget"
        ));
    }

    // ==================== 10. Real 4K Windranger 5-Skill + Craftable Dragon Lance (550g) Gate ====================
    let wr_craft_path = fixture_path("v0210_wr_craft_4k.png");
    if !wr_craft_path.is_file() {
        return Err(format!(
            "Real 4K Windranger craftable screenshot not found: {}",
            wr_craft_path.display()
        ));
    }
    let wr_craft_img = image::open(&wr_craft_path)
        .map_err(|e| format!("open {}: {e}", wr_craft_path.display()))?
        .to_rgba8();
    let wr_craft_shot = Shot::from_rgba_scaled(
        wr_craft_img.width(),
        wr_craft_img.height(),
        wr_craft_img.as_raw(),
        0,
    );
    let wr_craft_bag = vec![
        "item_power_treads".to_string(),
        "item_lifesteal".to_string(),
        "item_blade_of_alacrity".to_string(),
        "item_reaver".to_string(),
        "item_belt_of_strength".to_string(),
    ];
    let wr_craft_ctx = Ctx {
        hero: "npc_dota_hero_windrunner".to_string(),
        diff: 6,
        round: 7,
        bag: wr_craft_bag.clone(),
        gold: 719,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_wr_craft = Instant::now();
    let wr_craft_res = engine.analyze_shot(&wr_craft_shot, &wr_craft_ctx, 1.0)?;
    let wr_craft_ms = t_wr_craft.elapsed().as_secs_f64() * 1000.0;
    println!(
        "\n[10/10] Real 4K Windranger 5-Skill & Craftable Strip ({:.0}ms): shop_open={} cols={} unread={} craft={:?} craft_at={:?}",
        wr_craft_ms,
        wr_craft_res.shop.open,
        wr_craft_res.shop.cols.len(),
        wr_craft_res.shop.unread,
        wr_craft_res.shop.craft,
        wr_craft_res.shop.craft_at
    );
    // Note: in this live capture, Fulcrum v0.2.9's own `撒旦之邪力 · 差 631g` pill partially occludes
    // Col 1's total price (`unread <= 1`), which also verifies partial-unread resilience.
    if !wr_craft_res.shop.open || wr_craft_res.shop.cols.len() != 3 || wr_craft_res.shop.unread > 1 {
        return Err(format!(
            "FAIL: Windranger 4K craftable shop open={} cols={} unread={}",
            wr_craft_res.shop.open,
            wr_craft_res.shop.cols.len(),
            wr_craft_res.shop.unread
        ));
    }
    if !wr_craft_res.shop.craft.contains(&550) {
        return Err(format!(
            "FAIL: Windranger 4K bottom craftable strip missing 550g Dragon Lance; got {:?}",
            wr_craft_res.shop.craft
        ));
    }
    let wr_stars: HashSet<String> = [
        "item_dc_ballista".to_string(),
        "item_satanic".to_string(),
        "item_sange_and_yasha".to_string(),
    ]
    .into_iter()
    .collect();
    let wr_board = build_recommendation_board(
        &db,
        "npc_dota_hero_windrunner",
        Archetype::Physical,
        &wr_craft_bag,
        &wr_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let wr_scene = engine.build_overlay_scene(
        &wr_craft_res,
        &db,
        &wr_board,
        &wr_craft_bag,
        719,
        true,
        0,
        None,
    );
    let has_dragon_lance_craft = wr_scene.boxes.iter().any(|b| {
        b.kind == fulcrum::core::midway::shop::HighlightKind::PrimaryBuy
            && matches!(b.tag, fulcrum::core::midway::shop::OverlayTag::Finish(_))
    });
    if !has_dragon_lance_craft {
        return Err(format!(
            "FAIL: Windranger 4K craftable strip must highlight PrimaryBuy Finish; got: {:?}",
            wr_scene.boxes
        ));
    }
    // Fix 12b check: stale/delayed GSI bag omitting Blade of Alacrity MUST STILL trust the visually
    // recognized Dragon Lance icon in the craftable strip, while unrecognized `craft_ids=[None]` must never guess.
    let wr_stale_bag = vec!["item_belt_of_strength".to_string()];
    let wr_stale_board = build_recommendation_board(
        &db,
        "npc_dota_hero_windrunner",
        Archetype::Physical,
        &wr_stale_bag,
        &wr_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let wr_stale_scene = engine.build_overlay_scene(
        &wr_craft_res,
        &db,
        &wr_stale_board,
        &wr_stale_bag,
        719,
        true,
        0,
        None,
    );
    if !wr_stale_scene.boxes.iter().any(|b| {
        b.kind == fulcrum::core::midway::shop::HighlightKind::PrimaryBuy
            && matches!(b.tag, fulcrum::core::midway::shop::OverlayTag::Finish(_))
    }) {
        return Err(format!(
            "FAIL: Fix 12b stale GSI bag must still trust visually recognized Dragon Lance icon: {:?}",
            wr_stale_scene.boxes
        ));
    }
    let mut wr_no_icon_res = wr_craft_res.clone();
    wr_no_icon_res.shop.craft_ids = vec![None; wr_no_icon_res.shop.craft_at.len()];
    let wr_no_icon_scene = engine.build_overlay_scene(
        &wr_no_icon_res,
        &db,
        &wr_stale_board,
        &wr_stale_bag,
        719,
        true,
        0,
        None,
    );
    if wr_no_icon_scene.boxes.iter().any(|b| {
        matches!(b.tag, fulcrum::core::midway::shop::OverlayTag::Finish(_))
    }) {
        return Err(format!(
            "FAIL: Fix 12b unrecognized craft icon (`None`) must NEVER guess by price: {:?}",
            wr_no_icon_scene.boxes
        ));
    }

    // 11. Real 4K 3×3 Augment Socket-Picker Modal (`1586733606103941122`: `选择槽孔应用这个强化至`,
    //     `物品额外充能` Legendary -> must highlight `slot5` `item_dc_ballista` `推荐镶嵌 · 必选充能`)
    let socket_4k_path = fixture_path("v0211_socket_picker_4k.png");
    let socket_rgba = image::open(&socket_4k_path)
        .map_err(|e| format!("open socket 4k: {e}"))?
        .to_rgba8();
    let socket_shot =
        Shot::from_rgba_scaled(socket_rgba.width(), socket_rgba.height(), socket_rgba.as_raw(), 0);
    let socket_slots: [Option<String>; 9] = [
        Some("item_dc_boots_of_amok".to_string()),
        Some("item_dc_eye_of_the_guardian".to_string()),
        Some("item_satanic".to_string()),
        Some("item_yasha".to_string()),
        None,
        Some("item_dc_ballista".to_string()),
        None,
        None,
        None,
    ];
    let socket_bag: Vec<String> = socket_slots.iter().flatten().cloned().collect();
    let socket_ctx = Ctx {
        hero: "npc_dota_hero_windrunner".to_string(),
        diff: 6,
        round: 14,
        bag: socket_bag.clone(),
        gold: 3520,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let t_socket = Instant::now();
    let mut socket_res = engine.analyze_shot(&socket_shot, &socket_ctx, 1.0)?;
    socket_res.item_slots = socket_slots.clone();
    let socket_ms = t_socket.elapsed().as_secs_f64() * 1000.0;
    println!(
        "\n[11/11] Real 4K 3x3 Augment Socket-Picker Modal ({:.0}ms): shop_open={} scan={:?} in_combat={}",
        socket_ms, socket_res.shop.open, socket_res.socket_picker_scan, socket_res.in_combat
    );
    if socket_res.shop.open || socket_res.in_combat {
        return Err(format!(
            "FAIL: Socket-picker modal must have shop_open=false, in_combat=false; got shop_open={} in_combat={}",
            socket_res.shop.open, socket_res.in_combat
        ));
    }
    let Some(ref scan) = socket_res.socket_picker_scan else {
        return Err("FAIL: Socket-picker modal was not detected on 1586733606103941122".into());
    };
    if scan.affix_id != "item_dark_carnival_affix_item_extra_charge" {
        return Err(format!(
            "FAIL: expected item_dark_carnival_affix_item_extra_charge, got {}",
            scan.affix_id
        ));
    }
    let socket_stars: HashSet<String> = [
        "item_dc_ballista".to_string(),
        "item_dc_eye_of_the_guardian".to_string(),
        "item_satanic".to_string(),
        "item_dc_boots_of_amok".to_string(),
    ]
    .into_iter()
    .collect();
    let socket_board = build_recommendation_board(
        &db,
        "npc_dota_hero_windrunner",
        Archetype::Physical,
        &socket_bag,
        &socket_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let socket_scene = engine.build_overlay_scene(
        &socket_res,
        &db,
        &socket_board,
        &socket_bag,
        3520,
        true,
        0,
        None,
    );
    let Some(ref picker) = socket_scene.socket_picker else {
        return Err("FAIL: socket_scene.socket_picker is None".into());
    };
    if picker.kind != fulcrum::core::midway::pregame::SocketPickerKind::BestItem
        || picker.target_slot != Some(5)
        || picker.target_item_id.as_deref() != Some("item_dc_ballista")
        || !matches!(
            picker.tag,
            fulcrum::core::midway::pregame::SocketHintTag::Socket { .. }
        )
    {
        return Err(format!(
            "FAIL: expected BestItem slot5 item_dc_ballista Socket tag, got {picker:?}"
        ));
    }

    // 12. Real 4K Snapfire Craftable Strip (`1586741359551975504`: `可从物品栏合成:` shows
    //     `护腕` (`item_bracer`) icon + `216g` as a level-2 intermediate of starred `艾莫克之鞋`
    //     (`艾莫克之鞋 -> 臂甲 -> 护腕 -> 圆环+力量手套`) -> visual icon match MUST identify `item_bracer`
    //     and highlight `可合成` / `护腕 合→艾莫克之鞋 · 216g`!)
    let wg_4k_path = fixture_path("v0211_snapfire_craft_4k.png");
    let wg_shot = load_png_as_shot(&wg_4k_path)?;
    let wg_bag = vec![
        "item_power_treads".to_string(),
        "item_desolator".to_string(),
        "item_dragon_lance".to_string(),
        "item_cyclone".to_string(),
        "item_gauntlets".to_string(),
        "item_circlet".to_string(),
    ];
    let wg_ctx = Ctx {
        hero: "npc_dota_hero_snapfire".to_string(),
        diff: 6,
        round: 7,
        bag: wg_bag.clone(),
        gold: 2583,
        factor: 1.03,
        cap: 9,
        ..Default::default()
    };
    let t_wg = Instant::now();
    let wg_res = engine.analyze_shot(&wg_shot, &wg_ctx, 1.03)?;
    let wg_ms = t_wg.elapsed().as_secs_f64() * 1000.0;
    println!(
        "\n[12/12] Real 4K Snapfire Craftable Bracer->Ermacor ({:.0}ms): open={} unread={} craft={:?} craft_at={:?} craft_ids={:?} in_combat={}",
        wg_ms,
        wg_res.shop.open,
        wg_res.shop.unread,
        wg_res.shop.craft,
        wg_res.shop.craft_at,
        wg_res.shop.craft_ids,
        wg_res.in_combat
    );
    if !wg_res.shop.open || wg_res.in_combat {
        return Err(format!(
            "FAIL: Snapfire 4K craftable must have shop_open=true, in_combat=false; got open={} in_combat={}",
            wg_res.shop.open, wg_res.in_combat
        ));
    }
    if wg_res.shop.craft_ids.first().and_then(|o| o.as_deref()) != Some("item_bracer") {
        return Err(format!(
            "FAIL: Snapfire craft_ids must identify item_bracer by icon; got {:?}",
            wg_res.shop.craft_ids
        ));
    }
    let wg_stars: HashSet<String> = [
        "item_dc_ballista".to_string(),
        "item_greater_crit".to_string(),
        "item_treads_of_ermacor".to_string(),
        "item_watchers_gaze".to_string(),
        "item_satanic".to_string(),
        "item_wind_waker".to_string(),
    ]
    .into_iter()
    .collect();
    let wg_board = build_recommendation_board(
        &db,
        "npc_dota_hero_snapfire",
        Archetype::Physical,
        &wg_bag,
        &wg_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let wg_scene = engine.build_overlay_scene(
        &wg_res,
        &db,
        &wg_board,
        &wg_bag,
        2583,
        true,
        0,
        None,
    );
    let has_bracer_craft = wg_scene.boxes.iter().any(|b| {
        b.kind == fulcrum::core::midway::shop::HighlightKind::PrimaryBuy
            && matches!(b.tag, fulcrum::core::midway::shop::OverlayTag::Finish(_))
    });
    if !has_bracer_craft {
        return Err(format!(
            "FAIL: Snapfire 4K craftable strip must highlight PrimaryBuy Finish; got: {:?}",
            wg_scene.boxes
        ));
    }

    let total_10_ms = shop_ms
        + crumpy_ms
        + v026_shop_ms
        + rubick_ms
        + crumpy2_ms
        + timber1_ms
        + timber2_ms
        + wr_craft_ms
        + socket_ms
        + wg_ms;
    println!(
        "\n10x 4K OCR Timing Summary: total={:.0}ms, avg={:.0}ms/frame [shop1={:.0}ms, crumpy1={:.0}ms, shop2={:.0}ms, rubick={:.0}ms, crumpy2={:.0}ms, timber_owned={:.0}ms, timber_eul={:.0}ms, wr_craft={:.0}ms, socket_picker={:.0}ms, watchers_gaze={:.0}ms]",
        total_10_ms,
        total_10_ms / 10.0,
        shop_ms,
        crumpy_ms,
        v026_shop_ms,
        rubick_ms,
        crumpy2_ms,
        timber1_ms,
        timber2_ms,
        wr_craft_ms,
        socket_ms,
        wg_ms
    );

    // [13/13] Real 4K Oracle Lv1 Intro (`介绍 1:29`, 5-slot HUD `[0,1,2,4]` with omitted GSI `ability_points`)
    let oracle_path = fixture_path(V0212_ORACLE_SKILL_4K_PNG);
    if !oracle_path.is_file() {
        return Err(format!(
            "FAIL: missing v0.2.12 Oracle 4K screenshot: {}",
            oracle_path.display()
        ));
    }
    let oracle_shot = load_png_as_shot(&oracle_path)?;
    let oracle_ctx = Ctx {
        hero: "npc_dota_hero_oracle".to_string(),
        diff: 6,
        round: 1,
        bag: vec!["item_boots".to_string()],
        gold: 50,
        factor: 1.0,
        cap: 9,
        souvs: vec!["item_dark_carnival_relic_false_prophets_manuscripts".to_string()],
        ..Default::default()
    };
    let t_oracle = Instant::now();
    let oracle_res = engine.analyze_shot_with_skill_points(&oracle_shot, &oracle_ctx, 1.0, true)?;
    let oracle_ms = t_oracle.elapsed().as_secs_f64() * 1000.0;
    println!(
        "\n[13/13] Real 4K Oracle Lv1 Intro 5-Slot Skill-Up ({:.0}ms): open={} in_combat={} plus_btns={} souvs={:?}",
        oracle_ms,
        oracle_res.shop.open,
        oracle_res.in_combat,
        oracle_res.hud_plus_buttons.len(),
        oracle_res.souvenirs
    );
    if oracle_res.shop.open || oracle_res.in_combat {
        return Err(format!(
            "FAIL: Oracle Lv1 Intro must have shop_open=false, in_combat=false; got open={} in_combat={}",
            oracle_res.shop.open, oracle_res.in_combat
        ));
    }
    if oracle_res.hud_plus_buttons.len() != 4 {
        return Err(format!(
            "FAIL: Oracle Lv1 Intro must detect 4 gold '+' buttons [Q,W,E,R] across 5 slots; got {} ({:?})",
            oracle_res.hud_plus_buttons.len(),
            oracle_res.hud_plus_buttons
        ));
    }
    let oracle_place = fulcrum::core::midway::mom_place::Place::of(
        fulcrum::core::midway::mom_place::PixelRect::new(0, 0, oracle_shot.w, oracle_shot.h),
    );
    let mut sess = fulcrum::core::midway::MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
    let oracle_gsi_json = serde_json::json!({
        "map": {
            "customgamename": "dark_carnival",
            "game_state": "DOTA_GAMERULES_STATE_PRE_GAME",
            "matchid": "0"
        },
        "hero": {
            "id": 111,
            "name": "npc_dota_hero_oracle",
            "level": 1,
            "alive": true,
            "permanent_buffs": {
                "modifier_item_dark_carnival_relic_false_prophets_manuscripts": {}
            }
        },
        "player": { "gold": 50 },
        "items": { "slot0": { "name": "item_boots" } },
        "abilities": {
            "ability0": { "name": "oracle_fortunes_end_dc", "level": 0, "ultimate": false, "passive": false, "ability_active": true },
            "ability1": { "name": "oracle_fates_edict_dc", "level": 0, "ultimate": false, "passive": false, "ability_active": true },
            "ability2": { "name": "oracle_purifying_flames_dc", "level": 0, "ultimate": false, "passive": false, "ability_active": true },
            "ability3": { "name": "oracle_prognosticate", "level": 1, "ultimate": false, "passive": true, "ability_active": true },
            "ability4": { "name": "oracle_false_promise_dc", "level": 0, "ultimate": true, "passive": false, "ability_active": true }
        }
    });
    let hero_db = fulcrum::core::model::HeroDb::load_with_embedded_baseline(
        None,
        include_bytes!("../../assets/meta_matrix.json"),
    )?;
    let oracle_snap = fulcrum::core::gsi::parse_gsi_payload(
        oracle_gsi_json.to_string().as_bytes(),
        &hero_db,
    )?;
    assert_eq!(oracle_snap.mom_game.ability_points, None);
    sess.apply_gsi(&db, &oracle_snap, 1000);
    sess.apply_mom_analysis(&db, oracle_res.clone(), 1100);
    let hint_r = sess
        .overlay
        .skill_hint
        .as_ref()
        .ok_or("FAIL: Oracle Lv1 PRE_GAME with omitted ability_points must produce overlay.skill_hint")?;
    if hint_r.key_label != "R" || hint_r.ability_id != "oracle_false_promise_dc" {
        return Err(format!("FAIL: expected R (oracle_false_promise_dc), got {:?}", hint_r));
    }
    let (r_icon, r_plus) = fulcrum::core::midway::pregame::resolve_hud_skill_rects(
        &oracle_place,
        hint_r.slot_index,
        hint_r.total_slots,
        hint_r.key_label == "R",
        &sess.overlay.hud_plus_buttons,
    )
    .ok_or("FAIL: resolve_hud_skill_rects returned None for Oracle Lv1 R")?;
    if (r_plus.x - 0.524).abs() > 0.006 || ((r_icon.x + r_icon.w * 0.5) - (r_plus.x + r_plus.w * 0.5)).abs() > 0.002 {
        return Err(format!("FAIL: Oracle R box misaligned: icon={:?} plus={:?}", r_icon, r_plus));
    }
    let (q_icon, q_plus) = fulcrum::core::midway::pregame::resolve_hud_skill_rects(
        &oracle_place,
        0,
        4,
        false,
        &sess.overlay.hud_plus_buttons,
    )
    .ok_or("FAIL: resolve_hud_skill_rects returned None for Oracle Lv1 Q")?;
    if (q_plus.x - 0.403).abs() > 0.006 || ((q_icon.x + q_icon.w * 0.5) - (q_plus.x + q_plus.w * 0.5)).abs() > 0.002 {
        return Err(format!("FAIL: Oracle Q box misaligned: icon={:?} plus={:?}", q_icon, q_plus));
    }
    println!(
        "  Oracle Lv1 verified: R icon=({:.4},{:.4},{:.4},{:.4}) plus=({:.4},{:.4},{:.4},{:.4}) | Q plus_x={:.4}",
        r_icon.x, r_icon.y, r_icon.w, r_icon.h, r_plus.x, r_plus.y, r_plus.w, r_plus.h, q_plus.x
    );

    println!("\nALL 13 REAL-4K & PREGAME HARD GATES PASSED!");
    Ok(())
}
