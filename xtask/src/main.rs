mod meta_zh;

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fulcrum::core::atlas::{encode_atlas, PortraitAtlas};
use fulcrum::core::model::{HeroData, MetaMatrix};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::Value;
use zip::write::SimpleFileOptions;

fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(&manifest).to_path_buf()
}

fn usage() {
    eprintln!(
        "Fulcrum Pure-Rust Asset & Release Pipeline (xtask)\n\
         Usage:\n\
         \x20 cargo run -p xtask -- build-icon [--input <1024px.png>]\n\
         \x20 cargo run -p xtask -- build-portraits [--quality <70..100>]\n\
         \x20 cargo run -p xtask -- fetch-meta\n\
         \x20 cargo run -p xtask -- package [--exe <path/to/fulcrum.exe>] [--out <dir>]\n\
         \x20 cargo run -p xtask -- stitch-verify <ap.png> <cm.png> <pill.png> <out.png>"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        usage();
        std::process::exit(1);
    };

    let res = match cmd {
        "build-icon" => cmd_build_icon(&args[1..]),
        "build-portraits" => cmd_build_portraits(&args[1..]),
        "fetch-meta" => cmd_fetch_meta(),
        "package" => cmd_package(&args[1..]),
        "stitch-verify" => cmd_stitch_verify(&args[1..]),
        _ => {
            usage();
            Err(format!("Unknown subcommand: {cmd}"))
        }
    };

    if let Err(e) = res {
        eprintln!("xtask error: {e}");
        std::process::exit(1);
    }
}

/// Bake 256px `assets/icon.png` and multi-resolution `assets/fulcrum.ico` (256/64/48/32/16px)
/// from a transparent square PNG source.
fn cmd_build_icon(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let assets = root.join("assets");
    let mut input_path = assets.join("icon_source.png");

    let mut i = 0;
    while i < args.len() {
        if args[i] == "--input" {
            if let Some(p) = args.get(i + 1) {
                input_path = PathBuf::from(p);
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    if !input_path.is_file() {
        return Err(format!(
            "Icon source PNG not found: {} (pass --input <path.png>)",
            input_path.display()
        ));
    }

    let src = image::open(&input_path)
        .map_err(|e| format!("Failed to open icon source {}: {e}", input_path.display()))?;
    let rgba_src = src.to_rgba8();
    let (sw, sh) = rgba_src.dimensions();
    // Center-crop to square if slightly non-square
    let side = sw.min(sh);
    let square = DynamicImage::ImageRgba8(
        image::imageops::crop_imm(&rgba_src, (sw - side) / 2, (sh - side) / 2, side, side)
            .to_image(),
    );

    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;

    // Save 256x256 PNG
    let icon_256 = square.resize_exact(256, 256, FilterType::Lanczos3);
    let out_png = assets.join("icon.png");
    icon_256
        .save_with_format(&out_png, ImageFormat::Png)
        .map_err(|e| format!("Failed to write {}: {e}", out_png.display()))?;

    // Build multi-resolution ICO: 256, 64, 48, 32, 16px
    let sizes = [256u32, 64, 48, 32, 16];
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);
    for sz in sizes {
        let resized = square.resize_exact(sz, sz, FilterType::Lanczos3).to_rgba8();
        let icon_img = ico::IconImage::from_rgba_data(sz, sz, resized.into_raw());
        let entry = if sz >= 256 {
            ico::IconDirEntry::encode_as_png(&icon_img)
        } else {
            ico::IconDirEntry::encode(&icon_img)
        }
        .map_err(|e| format!("ICO encode failed for {sz}px: {e}"))?;
        icon_dir.add_entry(entry);
    }

    let out_ico = assets.join("fulcrum.ico");
    let mut f = File::create(&out_ico).map_err(|e| e.to_string())?;
    icon_dir
        .write(&mut f)
        .map_err(|e| format!("Failed to write {}: {e}", out_ico.display()))?;

    let png_kb = fs::metadata(&out_png).map(|m| m.len()).unwrap_or(0) as f64 / 1024.0;
    let ico_kb = fs::metadata(&out_ico).map(|m| m.len()).unwrap_or(0) as f64 / 1024.0;
    println!(
        "Baked icons from {} -> {} ({:.1} KB) & {} ({:.1} KB, sizes={:?})",
        input_path.display(),
        out_png.display(),
        png_kb,
        out_ico.display(),
        ico_kb,
        sizes
    );
    Ok(())
}

/// Fetch official Valve/Steam 16:9 hero portraits for all heroes in `assets/meta_matrix.json`,
/// resize to 160x90 (16:9), JPEG-compress into `assets/hero_portraits.bin` (target 2.0-3.0 MB).
fn cmd_build_portraits(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let meta_path = root.join("assets").join("meta_matrix.json");
    let meta_bytes = fs::read(&meta_path)
        .map_err(|e| format!("Failed to read {}: {e}", meta_path.display()))?;
    let matrix: MetaMatrix =
        serde_json::from_slice(&meta_bytes).map_err(|e| format!("Invalid meta_matrix.json: {e}"))?;

    let mut forced_quality: Option<u8> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--quality" {
            if let Some(q) = args.get(i + 1).and_then(|s| s.parse::<u8>().ok()) {
                forced_quality = Some(q.clamp(60, 100));
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    let cache_dir = root.join("target").join("portrait_cache");
    fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent("Fulcrum-AssetPipeline/0.2")
        .build();

    println!(
        "Fetching & caching Valve 16:9 portraits for {} heroes...",
        matrix.heroes.len()
    );

    let mut decoded_heroes: Vec<(u16, String, RgbaImage)> = Vec::with_capacity(matrix.heroes.len());
    for (idx, h) in matrix.heroes.iter().enumerate() {
        let short = h.npc.strip_prefix("npc_dota_hero_").unwrap_or(&h.npc);
        let cache_file = cache_dir.join(format!("{}_{}.png", h.id, short));

        let raw_bytes = if cache_file.is_file() {
            fs::read(&cache_file).map_err(|e| e.to_string())?
        } else {
            let bytes = download_hero_portrait(&agent, short)?;
            fs::write(&cache_file, &bytes).map_err(|e| e.to_string())?;
            if (idx + 1).is_multiple_of(20) || idx + 1 == matrix.heroes.len() {
                println!(
                    "  [{}/{}] downloaded {} ({})",
                    idx + 1,
                    matrix.heroes.len(),
                    h.zh,
                    short
                );
            }
            bytes
        };

        let img = image::load_from_memory(&raw_bytes)
            .map_err(|e| format!("Decode failed for hero {} ({}): {e}", h.id, short))?;
        // 160x90 exact 16:9: sharp at 150% HiDPI, full-atlas decoded RGBA = 7.3 MB (< 15 MB)
        let resized = img.resize_exact(160, 90, FilterType::Lanczos3).to_rgba8();
        decoded_heroes.push((h.id, h.zh.clone(), resized));
    }

    // Auto-tune JPEG quality to land cleanly inside the 2.0-3.0 MB target budget
    // while keeping maximum crispness.
    let encode_all = |quality: u8| -> Result<Vec<u8>, String> {
        let mut entries: Vec<(u16, Vec<u8>)> = Vec::with_capacity(decoded_heroes.len());
        for (hid, _, rgba) in &decoded_heroes {
            let rgb = DynamicImage::ImageRgba8(rgba.clone()).to_rgb8();
            let mut buf = Vec::with_capacity(20_000);
            let mut enc = JpegEncoder::new_with_quality(&mut buf, quality);
            enc.encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("JPEG encode failed for hero {hid}: {e}"))?;
            entries.push((*hid, buf));
        }
        encode_atlas(&entries)
    };

    let (chosen_q, atlas_bin) = if let Some(q) = forced_quality {
        (q, encode_all(q)?)
    } else {
        // Try high quality first (97 down to 82) to land inside 2.0-2.9 MB
        let mut best: Option<(u8, Vec<u8>)> = None;
        for q in [98u8, 97, 96, 95, 93, 90, 86, 82] {
            let bin = encode_all(q)?;
            let sz = bin.len();
            if (2_050_000..=2_950_000).contains(&sz) {
                best = Some((q, bin));
                break;
            }
            // If even Q=98 is under 2.05 MB, keep Q=98 as highest quality
            if q == 98 && sz < 2_050_000 {
                best = Some((q, bin));
                break;
            }
            best = Some((q, bin));
        }
        best.ok_or("failed to encode portrait atlas")?
    };

    // If Q=98 at 160x90 is still below 2.0 MB, upscale to 192x108 (still 10.5 MB decoded < 15 MB)
    // so portraits are even sharper and atlas lands squarely in 2-3 MB!
    let (final_dims, final_q, final_bin) = if forced_quality.is_none() && atlas_bin.len() < 1_950_000
    {
        let mut hi_entries: Vec<(u16, Vec<u8>)> = Vec::with_capacity(matrix.heroes.len());
        for h in &matrix.heroes {
            let short = h.npc.strip_prefix("npc_dota_hero_").unwrap_or(&h.npc);
            let cache_file = cache_dir.join(format!("{}_{}.png", h.id, short));
            let raw_bytes = fs::read(&cache_file).map_err(|e| e.to_string())?;
            let img = image::load_from_memory(&raw_bytes)
                .map_err(|e| format!("Decode failed for hero {}: {e}", h.id))?;
            let rgb = img
                .resize_exact(192, 108, FilterType::Lanczos3)
                .to_rgb8();
            let mut buf = Vec::with_capacity(24_000);
            let mut enc = JpegEncoder::new_with_quality(&mut buf, 94);
            enc.encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| e.to_string())?;
            hi_entries.push((h.id, buf));
        }
        let bin_hi = encode_atlas(&hi_entries)?;
        if bin_hi.len() <= 3_050_000 {
            ((192u32, 108u32), 94u8, bin_hi)
        } else {
            // Try Q=90 at 192x108
            let mut hi90: Vec<(u16, Vec<u8>)> = Vec::with_capacity(matrix.heroes.len());
            for h in &matrix.heroes {
                let short = h.npc.strip_prefix("npc_dota_hero_").unwrap_or(&h.npc);
                let cache_file = cache_dir.join(format!("{}_{}.png", h.id, short));
                let raw_bytes = fs::read(&cache_file).map_err(|e| e.to_string())?;
                let img = image::load_from_memory(&raw_bytes).map_err(|e| e.to_string())?;
                let rgb = img.resize_exact(192, 108, FilterType::Lanczos3).to_rgb8();
                let mut buf = Vec::with_capacity(20_000);
                let mut enc = JpegEncoder::new_with_quality(&mut buf, 90);
                enc.encode(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|e| e.to_string())?;
                hi90.push((h.id, buf));
            }
            ((192u32, 108u32), 90u8, encode_atlas(&hi90)?)
        }
    } else {
        ((160u32, 90u32), chosen_q, atlas_bin)
    };

    // Self-verify roundtrip
    let parsed = PortraitAtlas::parse(&final_bin)?;
    assert_eq!(parsed.len(), matrix.heroes.len());

    let out_path = root.join("assets").join("hero_portraits.bin");
    fs::write(&out_path, &final_bin).map_err(|e| e.to_string())?;

    let mb = final_bin.len() as f64 / (1024.0 * 1024.0);
    let decoded_mb =
        (final_dims.0 as f64 * final_dims.1 as f64 * 4.0 * parsed.len() as f64) / (1024.0 * 1024.0);
    println!(
        "Wrote {} ({} heroes, {}x{}, Q={}, {:.2} MB on disk, {:.2} MB full RGBA decoded)",
        out_path.display(),
        parsed.len(),
        final_dims.0,
        final_dims.1,
        final_q,
        mb,
        decoded_mb
    );
    Ok(())
}

fn download_hero_portrait(agent: &ureq::Agent, short: &str) -> Result<Vec<u8>, String> {
    let urls = [
        format!(
            "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/heroes/{short}.png"
        ),
        format!(
            "https://cdn.akamai.steamstatic.com/apps/dota2/images/dota_react/heroes/{short}.png"
        ),
        format!("https://cdn.dota2.com/apps/dota2/images/dota_react/heroes/{short}.png"),
    ];
    let mut last_err = String::new();
    for url in &urls {
        for attempt in 0..3 {
            match agent.get(url).call() {
                Ok(resp) => {
                    let mut buf = Vec::new();
                    resp.into_reader()
                        .take(5 * 1024 * 1024)
                        .read_to_end(&mut buf)
                        .map_err(|e| e.to_string())?;
                    if buf.len() > 200 {
                        return Ok(buf);
                    }
                    last_err = format!("tiny response ({} bytes) from {url}", buf.len());
                }
                Err(e) => {
                    last_err = format!("{url}: {e}");
                    std::thread::sleep(Duration::from_millis(500 * (attempt + 1)));
                }
            }
        }
    }
    Err(format!(
        "Failed to download portrait for `{short}`: {last_err}"
    ))
}

/// Pure Rust OpenDota matrix fetcher (migrated from `tools/fetch_opendota_matrix.py`).
fn cmd_fetch_meta() -> Result<(), String> {
    let root = repo_root();
    let cache_dir = root.join("target").join("opendota_cache");
    fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(25))
        .user_agent("Fulcrum-MatrixBuilder/0.2")
        .build();

    let stats_cache = cache_dir.join("heroStats.json");
    let hero_stats: Vec<Value> = if is_cache_fresh(&stats_cache, 86_400) {
        let s = fs::read_to_string(&stats_cache).map_err(|e| e.to_string())?;
        serde_json::from_str(&s).map_err(|e| e.to_string())?
    } else {
        println!("Fetching OpenDota /api/heroStats ...");
        let v = fetch_json_retry(&agent, "https://api.opendota.com/api/heroStats")?;
        let arr = v
            .as_array()
            .ok_or("heroStats response was not a JSON array")?
            .clone();
        fs::write(&stats_cache, serde_json::to_string(&arr).unwrap_or_default())
            .map_err(|e| e.to_string())?;
        arr
    };

    let mut sorted_stats = hero_stats;
    sorted_stats.sort_by_key(|h| h["id"].as_u64().unwrap_or(0));
    let valid_ids: HashSet<u16> = sorted_stats
        .iter()
        .filter_map(|h| h["id"].as_u64().map(|v| v as u16))
        .collect();

    println!(
        "Loaded {} heroes. Fetching per-hero matchups (rate-limited <=53 req/min)...",
        sorted_stats.len()
    );

    let mut heroes_out = Vec::with_capacity(sorted_stats.len());
    let mut req_count = 0usize;

    for (idx, stat) in sorted_stats.iter().enumerate() {
        let hid = stat["id"].as_u64().unwrap_or(0) as u16;
        let npc = stat["name"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("npc_dota_hero_{hid}"));
        let en = stat["localized_name"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| npc.clone());
        let short_npc = npc.strip_prefix("npc_dota_hero_").unwrap_or(&npc);

        let (zh, extra_aliases, roles_w, dims) = if let Some(m) = meta_zh::lookup_zh_meta(hid) {
            (
                m.zh.to_string(),
                m.aliases.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
                m.roles_w,
                m.dims,
            )
        } else {
            let (rw, dm) = infer_roles_and_dims(stat);
            (en.clone(), Vec::new(), rw, dm)
        };

        let mut aliases = Vec::new();
        for a in [short_npc.to_string(), en.to_lowercase(), zh.clone()]
            .into_iter()
            .chain(extra_aliases)
        {
            let clean = a.trim().to_lowercase();
            if !clean.is_empty() && !aliases.contains(&clean) {
                aliases.push(clean);
            }
        }

        let (winrate, picks) = high_mmr_winrate(stat);

        let m_cache = cache_dir.join(format!("matchup_{hid}.json"));
        let raw_m: Vec<Value> = if is_cache_fresh(&m_cache, 86_400) {
            let s = fs::read_to_string(&m_cache).map_err(|e| e.to_string())?;
            serde_json::from_str(&s).map_err(|e| e.to_string())?
        } else {
            if req_count > 0 {
                std::thread::sleep(Duration::from_millis(1120));
            }
            let url = format!("https://api.opendota.com/api/heroes/{hid}/matchups");
            let v = fetch_json_retry(&agent, &url)?;
            let arr = v.as_array().cloned().unwrap_or_default();
            fs::write(&m_cache, serde_json::to_string(&arr).unwrap_or_default())
                .map_err(|e| e.to_string())?;
            req_count += 1;
            if req_count.is_multiple_of(15) || idx + 1 == sorted_stats.len() {
                println!(
                    "  [{}/{}] fetched matchups for {} ({})",
                    idx + 1,
                    sorted_stats.len(),
                    en,
                    zh
                );
            }
            arr
        };

        let mut matchups: Vec<[u32; 3]> = raw_m
            .iter()
            .filter_map(|row| {
                let vs = row["hero_id"].as_u64()? as u16;
                let games = row["games_played"].as_u64()? as u32;
                let wins = row["wins"].as_u64()? as u32;
                if valid_ids.contains(&vs) && vs != hid && games >= 15 {
                    Some([vs as u32, games, wins])
                } else {
                    None
                }
            })
            .collect();
        matchups.sort_by_key(|m| m[0]);

        heroes_out.push(HeroData {
            id: hid,
            npc,
            en,
            zh,
            aliases,
            roles_w,
            dims,
            winrate,
            picks,
            matchups,
        });
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let payload = MetaMatrix {
        schema_version: 1,
        source: "OpenDota High-MMR (Divine+Immortal)".into(),
        updated_at: format!("unix:{now_secs}"),
        heroes: heroes_out,
    };

    let out_path = root.join("assets").join("meta_matrix.json");
    let json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    fs::write(&out_path, &json).map_err(|e| e.to_string())?;
    println!(
        "Wrote {} ({} heroes, {:.1} KB)",
        out_path.display(),
        payload.heroes.len(),
        json.len() as f64 / 1024.0
    );
    Ok(())
}

fn is_cache_fresh(path: &Path, max_age_secs: u64) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .map(|d| d.as_secs() < max_age_secs)
        .unwrap_or(false)
}

fn fetch_json_retry(agent: &ureq::Agent, url: &str) -> Result<Value, String> {
    let mut backoff = 2000u64;
    for attempt in 0..5 {
        match agent.get(url).set("Accept", "application/json").call() {
            Ok(resp) => return resp.into_json::<Value>().map_err(|e| e.to_string()),
            Err(e) => {
                eprintln!(
                    "  Retry {}/5 on {url}: {e} (sleep {}ms)",
                    attempt + 1,
                    backoff
                );
                std::thread::sleep(Duration::from_millis(backoff));
                backoff = (backoff * 2).min(30_000);
            }
        }
    }
    Err(format!("Failed to fetch {url} after 5 retries"))
}

fn infer_roles_and_dims(stat: &Value) -> ([f32; 5], [f32; 6]) {
    let roles: HashSet<&str> = stat["roles"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    let is_melee = stat["attack_type"].as_str() == Some("Melee");
    let attr = stat["primary_attr"].as_str().unwrap_or("str");

    let mut w = [0.2f32; 5];
    if roles.contains("Carry") {
        w[0] += 0.7;
        w[1] += 0.3;
    }
    if roles.contains("Nuker") && !roles.contains("Support") {
        w[1] += 0.5;
    }
    if roles.contains("Durable") || roles.contains("Initiator") {
        w[2] += 0.6;
    }
    if roles.contains("Support") {
        w[3] += 0.65;
        w[4] += 0.75;
        w[0] *= 0.2;
    }
    let mx = w.iter().copied().fold(0.0f32, f32::max).max(1.0);
    let roles_w = [
        (w[0] / mx * 100.0).round() / 100.0,
        (w[1] / mx * 100.0).round() / 100.0,
        (w[2] / mx * 100.0).round() / 100.0,
        (w[3] / mx * 100.0).round() / 100.0,
        (w[4] / mx * 100.0).round() / 100.0,
    ];
    let dims = [
        if roles.contains("Initiator") || roles.contains("Disabler") {
            0.75
        } else {
            0.30
        },
        if roles.contains("Durable") || (is_melee && attr == "str") {
            0.80
        } else {
            0.30
        },
        if roles.contains("Pusher") {
            0.80
        } else if roles.contains("Carry") {
            0.55
        } else {
            0.30
        },
        if roles.contains("Nuker") { 0.80 } else { 0.45 },
        if roles.contains("Carry") { 0.85 } else { 0.25 },
        0.70,
    ];
    (roles_w, dims)
}

fn high_mmr_winrate(stat: &Value) -> (f32, u32) {
    let mut picks =
        stat["8_pick"].as_u64().unwrap_or(0) + stat["7_pick"].as_u64().unwrap_or(0);
    let mut wins = stat["8_win"].as_u64().unwrap_or(0) + stat["7_win"].as_u64().unwrap_or(0);
    if picks < 200 {
        picks += stat["6_pick"].as_u64().unwrap_or(0) + stat["pro_pick"].as_u64().unwrap_or(0);
        wins += stat["6_win"].as_u64().unwrap_or(0) + stat["pro_win"].as_u64().unwrap_or(0);
    }
    if picks == 0 {
        return (0.5, 0);
    }
    let wr = ((wins as f64 + 25.0) / (picks as f64 + 50.0) * 10_000.0).round() / 10_000.0;
    (wr as f32, picks as u32)
}

/// Package a clean single-folder portable Windows ZIP for GitHub Releases distribution.
fn cmd_package(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let mut exe_path = root
        .join("target")
        .join("x86_64-pc-windows-msvc")
        .join("release")
        .join("fulcrum.exe");
    let mut out_dir = root.join("dist");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--exe" => {
                if let Some(p) = args.get(i + 1) {
                    exe_path = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--out" => {
                if let Some(p) = args.get(i + 1) {
                    out_dir = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }

    if !exe_path.is_file() {
        return Err(format!(
            "Release binary not found at {} (build first with `cargo xwin build --release --target x86_64-pc-windows-msvc` or pass --exe)",
            exe_path.display()
        ));
    }

    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let version = env!("CARGO_PKG_VERSION");
    let zip_path = out_dir.join(format!("Fulcrum-v{version}-win64-portable.zip"));
    let file = File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let exe_bytes = fs::read(&exe_path).map_err(|e| e.to_string())?;
    zip.start_file("Fulcrum/fulcrum.exe", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(&exe_bytes).map_err(|e| e.to_string())?;

    let readme_path = root.join("README.md");
    if readme_path.is_file() {
        let readme_bytes = fs::read(&readme_path).map_err(|e| e.to_string())?;
        zip.start_file("Fulcrum/README.md", opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(&readme_bytes).map_err(|e| e.to_string())?;
    }

    zip.finish().map_err(|e| e.to_string())?;
    let mb = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0) as f64 / (1024.0 * 1024.0);
    println!("Packaged portable release -> {} ({:.2} MB)", zip_path.display(), mb);
    Ok(())
}

/// Stitch 3 captured HUD PNGs (AP expanded, CM expanded, collapsed capsule) into a single
/// <= 1800px wide verification sheet on dark forged-iron backdrop.
fn cmd_stitch_verify(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err("Usage: stitch-verify <ap.png> <cm.png> <pill.png> <out.png>".into());
    }
    let ap = image::open(&args[0])
        .map_err(|e| format!("open {}: {e}", args[0]))?
        .to_rgba8();
    let cm = image::open(&args[1])
        .map_err(|e| format!("open {}: {e}", args[1]))?
        .to_rgba8();
    let pill = image::open(&args[2])
        .map_err(|e| format!("open {}: {e}", args[2]))?
        .to_rgba8();
    let out_path = Path::new(&args[3]);

    let pad = 32u32;
    let gap = 28u32;
    let total_w = pad * 2 + ap.width() + gap + cm.width();
    let top_h = ap.height().max(cm.height());
    let total_h = pad * 2 + top_h + gap + pill.height();

    let mut canvas = RgbaImage::from_pixel(total_w, total_h, Rgba([9, 11, 14, 255]));
    image::imageops::overlay(&mut canvas, &ap, pad as i64, pad as i64);
    image::imageops::overlay(&mut canvas, &cm, (pad + ap.width() + gap) as i64, pad as i64);

    let pill_x = (total_w.saturating_sub(pill.width())) / 2;
    let pill_y = pad + top_h + gap;
    image::imageops::overlay(&mut canvas, &pill, pill_x as i64, pill_y as i64);

    // Clamp width to <= 1800px if needed
    let final_img = if canvas.width() > 1800 {
        let new_w = 1800u32;
        let new_h = ((canvas.height() as f64) * (new_w as f64) / (canvas.width() as f64)).round()
            as u32;
        DynamicImage::ImageRgba8(canvas).resize_exact(new_w, new_h, FilterType::Lanczos3)
    } else {
        DynamicImage::ImageRgba8(canvas)
    };

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut cursor = Cursor::new(Vec::new());
    final_img
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    fs::write(out_path, cursor.into_inner()).map_err(|e| e.to_string())?;
    println!(
        "Stitched verification sheet -> {} ({}x{})",
        out_path.display(),
        final_img.width(),
        final_img.height()
    );
    Ok(())
}
