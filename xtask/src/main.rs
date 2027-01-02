mod clear_rank_verify;
mod cos_publish;
mod i18n_bake;
mod meta_zh;
mod midway_bake;
mod midway_n5;
mod midway_verify;
mod real4k_gate;

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dbt::core::atlas::{encode_atlas, PortraitAtlas};
use dbt::core::model::{HeroData, MetaMatrix};
use dbt::core::pe_dxbc::{
    contains_bytes, contains_missing_shader_sentinel, extract_latest_json_urls,
    extract_valid_dxbc_blobs, validate_pe64_header, DxbcShaderStage, MIN_EMBEDDED_DXBC_SHADERS,
};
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
        "Dota 2 Build Tracker (DBT) Pure-Rust Asset & Release Pipeline (xtask)\n\
         Usage:\n\
         \x20 cargo run -p xtask -- build-icon [--input <1024px.png>]\n\
         \x20 cargo run -p xtask -- build-portraits [--quality <70..100>]\n\
         \x20 cargo run -p xtask -- fetch-meta\n\
         \x20 cargo run -p xtask -- verify-pe --exe <path/to/dbt.exe> --channel <github|cos> [--expected-manifest-url <url>] [--expected-base-url <url>]\n\
         \x20 cargo run -p xtask -- package [--exe <path/to/dbt.exe>] [--out <dir>] [--channel <github|cos>]\n\
         \x20 cargo run -p xtask -- init-signing-key\n\
         \x20 cargo run -p xtask -- sign-github-manifest --notes \"<release notes>\" [--exe <path>] [--out <dir>] [--new-url-only]\n\
         \x20 cargo run -p xtask -- publish-cos --notes \"<release notes>\" [--exe <path>] [--out <dir>]\n\
         \x20 cargo run -p xtask -- build-midway [--src <midway-repo>] [--offline]\n\
         \x20 cargo run -p xtask -- build-models-pack [--src <dir>] [--out <zip>]\n\
         \x20 cargo run -p xtask -- verify-real-4k [--models <dir>]\n\
         \x20 cargo run -p xtask -- render-midway-verify [<out.png>]\n\
         \x20 cargo run -p xtask -- render-fix-verify [<out.png>]\n\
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
        "verify-pe" => cmd_verify_pe(&args[1..]),
        "package" => cmd_package(&args[1..]),
        "init-signing-key" => cos_publish::cmd_init_signing_key(),
        "sign-github-manifest" => {
            cos_publish::cmd_sign_github_manifest(&repo_root(), &args[1..], cmd_package)
        }
        "publish-cos" => cos_publish::cmd_publish_cos(&repo_root(), &args[1..], cmd_package),
        "build-midway" => midway_bake::cmd_build_midway(&repo_root(), &args[1..]),
        "bake-item-stats" => midway_bake::cmd_bake_item_stats(&repo_root()),
        "bake-aug-icons" => midway_bake::cmd_bake_aug_icons(&repo_root(), &args[1..]),
        "bake-midway-n5" => midway_n5::cmd_bake_midway_n5(&repo_root(), &args[1..]),
        "bake-subitem-timings" => midway_n5::cmd_bake_subitem_timings(&repo_root(), &args[1..]),
        "bake-arch-aug-deltas" => midway_n5::cmd_bake_arch_aug_deltas(&repo_root(), &args[1..]),
        "bake-i18n" => i18n_bake::cmd_bake_i18n(&repo_root()),
        "build-models-pack" => real4k_gate::cmd_build_models_pack(&repo_root(), &args[1..]),
        "verify-real-4k" => real4k_gate::cmd_verify_real_4k(&repo_root(), &args[1..]),
        "bench-frame" => real4k_gate::cmd_bench_frame(&repo_root(), &args[1..]),
        "render-midway-verify" => midway_verify::cmd_render_midway_verify(&repo_root(), &args[1..]),
        "render-v026-3x4k" => midway_verify::cmd_render_v026_3x4k(&repo_root(), &args[1..]),
        "render-v027-grid" => midway_verify::cmd_render_v027_grid(&repo_root(), &args[1..]),
        "render-v028-grid" => midway_verify::cmd_render_v028_grid(&repo_root(), &args[1..]),
        "render-v029-verify" => midway_verify::cmd_render_v029_verify(&repo_root(), &args[1..]),
        "render-v0210-verify" => midway_verify::cmd_render_v0210_verify(&repo_root(), &args[1..]),
        "render-v0211-verify" => midway_verify::cmd_render_v0211_verify(&repo_root(), &args[1..]),
        "render-v0212-verify" => midway_verify::cmd_render_v0212_verify(&repo_root(), &args[1..]),
        "render-v031-verify" => midway_verify::cmd_render_v031_verify(&repo_root(), &args[1..]),
        "render-v032-verify" => midway_verify::cmd_render_v032_verify(&repo_root(), &args[1..]),
        "render-v035-verify" => midway_verify::cmd_render_v035_verify(&repo_root(), &args[1..]),
        "render-hover-audit" => midway_verify::cmd_render_hover_audit(&repo_root(), &args[1..]),
        "render-n5-ui-grid" => midway_verify::cmd_render_n5_ui_grid(&repo_root(), &args[1..]),
        "render-npc-review" => clear_rank_verify::cmd_render_npc_review(&repo_root(), &args[1..]),
        "render-fix-verify" => midway_verify::cmd_render_fix_verify(&repo_root(), &args[1..]),
        "verify-clear-rank" => clear_rank_verify::cmd_verify_clear_rank(&repo_root(), &args[1..]),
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

/// Bake 256px `assets/icon.png` and multi-resolution `assets/dbt.ico` (256/64/48/32/16px).
/// Defaults to 100% deterministic pure-Rust `resvg` rasterization of the 3-tier optical SVG
/// masters (`assets/icons/dbt-256.svg`, `dbt-32.svg`, `dbt-16.svg`). Also supports legacy
/// `--input <path.png>` raster baking.
fn cmd_build_icon(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let assets = root.join("assets");
    let mut input_path: Option<PathBuf> = None;
    let mut verify_out: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                if let Some(p) = args.get(i + 1) {
                    input_path = Some(PathBuf::from(p));
                    i += 2;
                    continue;
                }
            }
            "--verify" => {
                if let Some(p) = args.get(i + 1) {
                    verify_out = Some(PathBuf::from(p));
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }

    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
    let out_png = assets.join("icon.png");
    let out_ico = assets.join("dbt.ico");
    let sizes = [256u32, 64, 48, 32, 16];
    let mut icon_dir = ico::IconDir::new(ico::ResourceType::Icon);

    if let Some(png_input) = input_path {
        if !png_input.is_file() {
            return Err(format!("Icon source PNG not found: {}", png_input.display()));
        }
        let src = image::open(&png_input)
            .map_err(|e| format!("Failed to open icon source {}: {e}", png_input.display()))?;
        let rgba_src = src.to_rgba8();
        let (sw, sh) = rgba_src.dimensions();
        let side = sw.min(sh);
        let square = DynamicImage::ImageRgba8(
            image::imageops::crop_imm(&rgba_src, (sw - side) / 2, (sh - side) / 2, side, side)
                .to_image(),
        );
        let tight_square = crop_opaque_square(&rgba_src);
        let icon_256 = square.resize_exact(256, 256, FilterType::Lanczos3);
        icon_256
            .save_with_format(&out_png, ImageFormat::Png)
            .map_err(|e| format!("Failed to write {}: {e}", out_png.display()))?;

        for sz in sizes {
            let mut resized = if sz <= 32 {
                tight_square
                    .resize_exact(sz, sz, FilterType::Lanczos3)
                    .to_rgba8()
            } else {
                square
                    .resize_exact(sz, sz, FilterType::Lanczos3)
                    .to_rgba8()
            };
            if sz <= 32 {
                enhance_small_icon(&mut resized, sz);
            }
            let icon_img = ico::IconImage::from_rgba_data(sz, sz, resized.into_raw());
            let entry = if sz >= 256 {
                ico::IconDirEntry::encode_as_png(&icon_img)
            } else {
                ico::IconDirEntry::encode(&icon_img)
            }
            .map_err(|e| format!("ICO encode failed for {sz}px: {e}"))?;
            icon_dir.add_entry(entry);
        }
    } else {
        // Pure-Rust 3-tier optical SVG rasterization via resvg
        let icons_dir = assets.join("icons");
        let svg_256 = icons_dir.join("dbt-256.svg");
        let svg_32 = icons_dir.join("dbt-32.svg");
        let svg_16 = icons_dir.join("dbt-16.svg");
        for p in [&svg_256, &svg_32, &svg_16] {
            if !p.is_file() {
                return Err(format!("3-tier SVG master missing: {}", p.display()));
            }
        }
        let rasterize_svg = |svg_path: &Path, sz: u32| -> Result<RgbaImage, String> {
            let svg_bytes =
                fs::read(svg_path).map_err(|e| format!("read {}: {e}", svg_path.display()))?;
            let opt = resvg::usvg::Options::default();
            let tree = resvg::usvg::Tree::from_data(&svg_bytes, &opt)
                .map_err(|e| format!("parse {}: {e}", svg_path.display()))?;
            let mut pixmap = resvg::tiny_skia::Pixmap::new(sz, sz)
                .ok_or_else(|| format!("Pixmap::new({sz}) failed"))?;
            let sx = sz as f32 / tree.size().width();
            let sy = sz as f32 / tree.size().height();
            let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
            resvg::render(&tree, transform, &mut pixmap.as_mut());
            // Un-premultiply tiny_skia RGBA into straight RGBA8
            let mut out = RgbaImage::new(sz, sz);
            for (idx, chunk) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
                let a = chunk[3];
                let (r, g, b) = if a == 0 {
                    (0, 0, 0)
                } else if a == 255 {
                    (chunk[0], chunk[1], chunk[2])
                } else {
                    let af = a as f32 / 255.0;
                    (
                        (chunk[0] as f32 / af).round().clamp(0.0, 255.0) as u8,
                        (chunk[1] as f32 / af).round().clamp(0.0, 255.0) as u8,
                        (chunk[2] as f32 / af).round().clamp(0.0, 255.0) as u8,
                    )
                };
                out.put_pixel((idx as u32) % sz, (idx as u32) / sz, Rgba([r, g, b, a]));
            }
            Ok(out)
        };

        let img_256 = rasterize_svg(&svg_256, 256)?;
        DynamicImage::ImageRgba8(img_256.clone())
            .save_with_format(&out_png, ImageFormat::Png)
            .map_err(|e| format!("Failed to write {}: {e}", out_png.display()))?;

        for sz in sizes {
            let src_svg = match sz {
                16 => &svg_16,
                32 => &svg_32,
                _ => &svg_256,
            };
            let rgba = if sz == 256 {
                img_256.clone()
            } else {
                rasterize_svg(src_svg, sz)?
            };
            let icon_img = ico::IconImage::from_rgba_data(sz, sz, rgba.into_raw());
            let entry = if sz >= 256 {
                ico::IconDirEntry::encode_as_png(&icon_img)
            } else {
                ico::IconDirEntry::encode(&icon_img)
            }
            .map_err(|e| format!("ICO encode failed for {sz}px: {e}"))?;
            icon_dir.add_entry(entry);
        }
    }

    let mut f = File::create(&out_ico).map_err(|e| e.to_string())?;
    icon_dir
        .write(&mut f)
        .map_err(|e| format!("Failed to write {}: {e}", out_ico.display()))?;

    let png_kb = fs::metadata(&out_png).map(|m| m.len()).unwrap_or(0) as f64 / 1024.0;
    let ico_kb = fs::metadata(&out_ico).map(|m| m.len()).unwrap_or(0) as f64 / 1024.0;
    println!(
        "Baked icons -> {} ({:.1} KB) & {} ({:.1} KB, sizes={:?})",
        out_png.display(),
        png_kb,
        out_ico.display(),
        ico_kb,
        sizes
    );

    if let Some(vpath) = verify_out {
        render_ico_verification_sheet(&out_ico, &vpath)?;
    }
    Ok(())
}

fn crop_opaque_square(img: &RgbaImage) -> DynamicImage {
    let (w, h) = img.dimensions();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] > 24 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x >= max_x || min_y >= max_y {
        return DynamicImage::ImageRgba8(img.clone());
    }
    let bw = max_x - min_x + 1;
    let bh = max_y - min_y + 1;
    let side = bw.max(bh).min(w).min(h);
    let cx = (min_x + max_x) / 2;
    let cy = (min_y + max_y) / 2;
    let x0 = cx.saturating_sub(side / 2).min(w - side);
    let y0 = cy.saturating_sub(side / 2).min(h - side);
    DynamicImage::ImageRgba8(image::imageops::crop_imm(img, x0, y0, side, side).to_image())
}

/// Sharpen and boost Radiant/Dire faction & central bronze diamond clarity for 16px/32px tray icons.
fn enhance_small_icon(img: &mut RgbaImage, sz: u32) {
    let (w, h) = img.dimensions();
    let orig = img.clone();
    let sharp = if sz <= 16 { 0.55f32 } else { 0.35f32 };
    let sat_boost = if sz <= 16 { 1.48f32 } else { 1.24f32 };
    let gamma = if sz <= 16 { 0.86f32 } else { 0.93f32 };
    let contrast = if sz <= 16 { 1.16f32 } else { 1.08f32 };

    let wf = w as f32;
    let hf = h as f32;

    for y in 0..h {
        for x in 0..w {
            let p = orig.get_pixel(x, y);
            let mut a = p[3];
            if a == 0 {
                continue;
            }

            // 3x3 gentle unsharp mask on RGB
            let mut sum = [0.0f32; 3];
            let mut cnt = 0.0f32;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = (x as i32 + dx).clamp(0, w as i32 - 1) as u32;
                    let ny = (y as i32 + dy).clamp(0, h as i32 - 1) as u32;
                    let np = orig.get_pixel(nx, ny);
                    if np[3] > 20 {
                        let wt = if dx == 0 && dy == 0 { 0.0 } else { 1.0 };
                        sum[0] += np[0] as f32 * wt;
                        sum[1] += np[1] as f32 * wt;
                        sum[2] += np[2] as f32 * wt;
                        cnt += wt;
                    }
                }
            }

            let mut rgb = [p[0] as f32, p[1] as f32, p[2] as f32];
            if cnt > 0.0 {
                for c in 0..3 {
                    let blur = sum[c] / cnt;
                    rgb[c] = (rgb[c] + (rgb[c] - blur) * sharp).clamp(0.0, 255.0);
                }
            }

            // Normalize 0..1, lift dark stone shadows, boost contrast & faction saturation
            let mut r = (rgb[0] / 255.0).powf(gamma);
            let mut g = (rgb[1] / 255.0).powf(gamma);
            let mut b = (rgb[2] / 255.0).powf(gamma);

            let luma = 0.299 * r + 0.587 * g + 0.114 * b;
            r = (luma + (r - luma) * sat_boost).clamp(0.0, 1.0);
            g = (luma + (g - luma) * sat_boost).clamp(0.0, 1.0);
            b = (luma + (b - luma) * sat_boost).clamp(0.0, 1.0);

            // Targeted boost for Radiant emerald (upper-left), Dire crimson (lower-right),
            // and central bronze diamond so 16px never muddies to gray
            let nx = (x as f32 + 0.5) / wf - 0.5;
            let ny = (y as f32 + 0.5) / hf - 0.5;
            let manhattan = nx.abs() + ny.abs();
            let in_center_diamond = manhattan < 0.24;
            let on_diag = (nx + ny).abs() < 0.08 && nx.abs() < 0.36 && ny.abs() < 0.36;

            if in_center_diamond || on_diag {
                let lift = if sz <= 16 { 1.18 } else { 1.10 };
                r = (r * lift).min(1.0);
                g = (g * (lift * 0.96)).min(1.0);
                b = (b * (lift * 0.88)).min(1.0);
            } else if nx.abs() < 0.38 && ny.abs() < 0.38 {
                if nx + ny < -0.04 && g >= r * 0.92 {
                    // Radiant emerald quadrant
                    g = (g * if sz <= 16 { 1.24 } else { 1.12 }).min(1.0);
                    b = (b * 1.05).min(1.0);
                } else if nx + ny > 0.04 && r >= g {
                    // Dire crimson volcanic quadrant
                    r = (r * if sz <= 16 { 1.32 } else { 1.15 }).min(1.0);
                    g *= 0.90;
                    b *= 0.88;
                }
            }

            r = ((r - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
            g = ((g - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
            b = ((b - 0.5) * contrast + 0.5).clamp(0.0, 1.0);

            if sz <= 16 {
                a = if a < 45 {
                    0
                } else if a > 195 {
                    255
                } else {
                    a
                };
            }

            img.put_pixel(
                x,
                y,
                Rgba([
                    (r * 255.0).round() as u8,
                    (g * 255.0).round() as u8,
                    (b * 255.0).round() as u8,
                    a,
                ]),
            );
        }
    }
}

/// Decode the actual baked `.ico` file and compose a dark/light verification sheet
/// showing 256 / 64 / 32 / 16px at 1:1 plus 4x nearest-neighbor zoomed 32px & 16px previews.
fn render_ico_verification_sheet(ico_path: &Path, out_path: &Path) -> Result<(), String> {
    let mut f = File::open(ico_path).map_err(|e| e.to_string())?;
    let icon_dir = ico::IconDir::read(&mut f).map_err(|e| format!("read ICO failed: {e}"))?;

    let target_sizes = [256u32, 64, 32, 16];
    let mut frames: Vec<(u32, RgbaImage)> = Vec::new();
    for sz in target_sizes {
        let entry = icon_dir
            .entries()
            .iter()
            .find(|e| e.width() == sz && e.height() == sz)
            .ok_or_else(|| format!("ICO missing {sz}x{sz} frame"))?;
        let decoded = entry
            .decode()
            .map_err(|e| format!("ICO decode {sz}px failed: {e}"))?;
        let img = RgbaImage::from_raw(sz, sz, decoded.rgba_data().to_vec())
            .ok_or_else(|| format!("Invalid RGBA buffer for {sz}px"))?;
        frames.push((sz, img));
    }

    let pad = 32u32;
    let gap = 32u32;
    let row_h = 304u32;
    // Row layout: 256, 64, 32, 16, [gap], 32@4x (128), 16@4x (64)
    let row_w = pad * 2 + 256 + gap + 64 + gap + 32 + gap + 16 + gap + 128 + gap + 64;
    let mut sheet = RgbaImage::from_pixel(row_w, row_h * 2, Rgba([0, 0, 0, 255]));

    let bgs = [Rgba([28, 30, 34, 255]), Rgba([238, 241, 245, 255])];
    for (row_idx, bg) in bgs.iter().enumerate() {
        let y0 = (row_idx as u32) * row_h;
        for y in y0..(y0 + row_h) {
            for x in 0..row_w {
                sheet.put_pixel(x, y, *bg);
            }
        }
        let mut x = pad;
        for (sz, img) in &frames {
            let iy = y0 + (row_h - *sz) / 2;
            image::imageops::overlay(&mut sheet, img, x as i64, iy as i64);
            x += *sz + gap;
        }
        // 4x nearest-neighbor zoom of 32px & 16px for ruthless pixel-level audit
        for &(sz, zoom) in &[(32u32, 4u32), (16u32, 4u32)] {
            if let Some((_, img)) = frames.iter().find(|(s, _)| *s == sz) {
                let z = DynamicImage::ImageRgba8(img.clone())
                    .resize_exact(sz * zoom, sz * zoom, FilterType::Nearest)
                    .to_rgba8();
                let iy = y0 + (row_h - z.height()) / 2;
                image::imageops::overlay(&mut sheet, &z, x as i64, iy as i64);
                x += z.width() + gap;
            }
        }
    }

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    DynamicImage::ImageRgba8(sheet)
        .save_with_format(out_path, ImageFormat::Png)
        .map_err(|e| format!("Failed to write {}: {e}", out_path.display()))?;
    println!(
        "Wrote ICO verification sheet -> {} ({}x{})",
        out_path.display(),
        row_w,
        row_h * 2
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
        .user_agent("DBT-AssetPipeline/0.5")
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
        .user_agent("DBT-MatrixBuilder/0.5")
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
    let mut payload = MetaMatrix {
        schema_version: 1,
        source: "OpenDota High-MMR (Divine+Immortal)".into(),
        updated_at: format!("unix:{now_secs}"),
        heroes: heroes_out,
    };

    let out_path = root.join("assets").join("meta_matrix.json");
    if let Ok(existing_bytes) = fs::read(&out_path) {
        if let Ok(existing_matrix) = serde_json::from_slice::<MetaMatrix>(&existing_bytes) {
            payload.merge_missing_heroes_from(&existing_matrix);
        }
    }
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

const GITHUB_OPEN_SOURCE_MANIFEST_URL: &str =
    "https://github.com/rinchan-hoshino/dota2-build-tracker/releases/latest/download/latest.json";
const GITHUB_OPEN_SOURCE_UPDATE_BASE_URL: &str =
    "https://github.com/rinchan-hoshino/dota2-build-tracker/releases/download/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseChannel {
    GitHub,
    Cos,
}

impl ReleaseChannel {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "github" | "gh" | "oss" => Ok(Self::GitHub),
            "cos" | "custom" => Ok(Self::Cos),
            other => Err(format!(
                "Invalid release channel `{other}` (expected `github` or `cos`)"
            )),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Cos => "Cos",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeVerifyReport {
    pub channel: ReleaseChannel,
    pub exe_size: usize,
    pub dxbc_total: usize,
    pub dxbc_vertex: usize,
    pub dxbc_pixel: usize,
    pub latest_json_urls: Vec<String>,
}

/// Hard release gate for Windows `dbt.exe` binaries (PE64 + DXBC shaders + channel isolation).
pub fn verify_windows_release_pe(
    exe_path: &Path,
    channel: ReleaseChannel,
) -> Result<PeVerifyReport, String> {
    verify_windows_release_pe_with_expected(exe_path, channel, None, None)
}

/// Hard release gate with optional exact expected COS manifest/base/models URLs.
pub fn verify_windows_release_pe_with_expected(
    exe_path: &Path,
    channel: ReleaseChannel,
    expected_manifest_url: Option<&str>,
    expected_base_url: Option<&str>,
) -> Result<PeVerifyReport, String> {
    if !exe_path.is_file() {
        return Err(format!(
            "PE verification failed: executable not found at {}",
            exe_path.display()
        ));
    }
    let bytes = fs::read(exe_path)
        .map_err(|e| format!("PE verification failed: read {}: {e}", exe_path.display()))?;
    verify_windows_release_pe_bytes(
        &bytes,
        channel,
        expected_manifest_url,
        expected_base_url,
        None,
    )
    .map_err(|e| format!("PE verification failed for {}: {e}", exe_path.display()))
}

pub fn verify_windows_release_pe_bytes(
    bytes: &[u8],
    channel: ReleaseChannel,
    expected_manifest_url: Option<&str>,
    expected_base_url: Option<&str>,
    expected_models_url: Option<&str>,
) -> Result<PeVerifyReport, String> {
    // 1. Validate MZ + PE64 (AMD64, PE32+) header
    validate_pe64_header(bytes)?;

    // 2. Reject binaries compiled with 0-byte placeholder shaders
    if contains_missing_shader_sentinel(bytes) {
        return Err(
            "binary contains `gpui_renderer_d3d11` empty-shader runtime error sentinel (rebuild with valid GPUI_SHADERS_DIR)".into(),
        );
    }

    // 3. Parse and count structurally valid embedded DXBC shader containers
    let blobs = extract_valid_dxbc_blobs(bytes);
    let dxbc_vertex = blobs
        .iter()
        .filter(|b| b.stage == DxbcShaderStage::Vertex)
        .count();
    let dxbc_pixel = blobs
        .iter()
        .filter(|b| b.stage == DxbcShaderStage::Pixel)
        .count();
    if blobs.len() < MIN_EMBEDDED_DXBC_SHADERS || dxbc_vertex < 7 || dxbc_pixel < 7 {
        return Err(format!(
            "insufficient valid embedded DXBC shaders: total={} (vs={}, ps={}), require total>={}, vs>=7, ps>=7",
            blobs.len(),
            dxbc_vertex,
            dxbc_pixel,
            MIN_EMBEDDED_DXBC_SHADERS
        ));
    }

    // 4. Strict dual-channel isolation (prevent GitHub <-> COS binary cross-contamination)
    let latest_json_urls = extract_latest_json_urls(bytes);
    match channel {
        ReleaseChannel::GitHub => {
            if contains_bytes(bytes, b".myqcloud.com") {
                return Err(
                    "GitHub release binary contains forbidden private COS mirror domain (.myqcloud.com)".into(),
                );
            }
            if !contains_bytes(bytes, GITHUB_OPEN_SOURCE_MANIFEST_URL.as_bytes())
                || !contains_bytes(bytes, GITHUB_OPEN_SOURCE_UPDATE_BASE_URL.as_bytes())
            {
                return Err(format!(
                    "GitHub release binary missing expected GitHub updater URL ({GITHUB_OPEN_SOURCE_MANIFEST_URL})"
                ));
            }
            let non_github_manifests: Vec<&String> = latest_json_urls
                .iter()
                .filter(|u| u.as_str() != GITHUB_OPEN_SOURCE_MANIFEST_URL)
                .collect();
            if !non_github_manifests.is_empty() {
                return Err(format!(
                    "GitHub release binary contains non-GitHub manifest URLs: {non_github_manifests:?}"
                ));
            }
        }
        ReleaseChannel::Cos => {
            if contains_bytes(bytes, GITHUB_OPEN_SOURCE_MANIFEST_URL.as_bytes())
                || contains_bytes(bytes, GITHUB_OPEN_SOURCE_UPDATE_BASE_URL.as_bytes())
            {
                return Err(
                    "COS channel gate rejected an open-source GitHub binary! Rebuild with `--features custom-update-channel` and COS env vars".into(),
                );
            }
            let non_github_manifests: Vec<&String> = latest_json_urls
                .iter()
                .filter(|u| u.as_str() != GITHUB_OPEN_SOURCE_MANIFEST_URL)
                .collect();
            if non_github_manifests.is_empty() {
                return Err(
                    "COS release binary does not embed any custom `https://.../latest.json` manifest URL".into(),
                );
            }
            if let Some(exp_manifest) = expected_manifest_url {
                if !contains_bytes(bytes, exp_manifest.as_bytes()) {
                    return Err(format!(
                        "COS release binary missing expected manifest URL `{exp_manifest}` (found: {latest_json_urls:?})"
                    ));
                }
            }
            if let Some(exp_base) = expected_base_url {
                if !contains_bytes(bytes, exp_base.as_bytes()) {
                    return Err(format!(
                        "COS release binary missing expected update base URL `{exp_base}`"
                    ));
                }
            }
            if let Some(exp_models) = expected_models_url {
                if !contains_bytes(bytes, exp_models.as_bytes()) {
                    return Err(format!(
                        "COS release binary missing expected models pack URL `{exp_models}`"
                    ));
                }
            }
        }
    }

    Ok(PeVerifyReport {
        channel,
        exe_size: bytes.len(),
        dxbc_total: blobs.len(),
        dxbc_vertex,
        dxbc_pixel,
        latest_json_urls,
    })
}

fn cmd_verify_pe(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let mut exe_path = root
        .join("target")
        .join("x86_64-pc-windows-msvc")
        .join("release")
        .join("dbt.exe");
    let mut channel: Option<ReleaseChannel> = None;
    let mut expected_manifest_url: Option<String> = None;
    let mut expected_base_url: Option<String> = None;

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
            "--channel" => {
                if let Some(c) = args.get(i + 1) {
                    channel = Some(ReleaseChannel::parse(c)?);
                    i += 2;
                    continue;
                }
            }
            "--expected-manifest-url" => {
                if let Some(u) = args.get(i + 1) {
                    expected_manifest_url = Some(u.clone());
                    i += 2;
                    continue;
                }
            }
            "--expected-base-url" => {
                if let Some(u) = args.get(i + 1) {
                    expected_base_url = Some(u.clone());
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let channel = channel.ok_or("Missing required `--channel <github|cos>` for verify-pe")?;
    let report = verify_windows_release_pe_with_expected(
        &exe_path,
        channel,
        expected_manifest_url.as_deref(),
        expected_base_url.as_deref(),
    )?;
    println!(
        "PE_VERIFY_OK channel={} exe={} size={} dxbc={} (vs={}, ps={}) manifests={:?}",
        report.channel.label(),
        exe_path.display(),
        report.exe_size,
        report.dxbc_total,
        report.dxbc_vertex,
        report.dxbc_pixel,
        report.latest_json_urls
    );
    Ok(())
}

/// Package a clean single-folder portable Windows ZIP for release distribution.
fn cmd_package(args: &[String]) -> Result<(), String> {
    let root = repo_root();
    let mut exe_path = root
        .join("target")
        .join("x86_64-pc-windows-msvc")
        .join("release")
        .join("dbt.exe");
    let mut out_dir = root.join("dist");
    let mut channel = ReleaseChannel::GitHub;
    let mut expected_manifest_url: Option<String> = None;
    let mut expected_base_url: Option<String> = None;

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
            "--channel" => {
                if let Some(c) = args.get(i + 1) {
                    channel = ReleaseChannel::parse(c)?;
                    i += 2;
                    continue;
                }
            }
            "--expected-manifest-url" => {
                if let Some(u) = args.get(i + 1) {
                    expected_manifest_url = Some(u.clone());
                    i += 2;
                    continue;
                }
            }
            "--expected-base-url" => {
                if let Some(u) = args.get(i + 1) {
                    expected_base_url = Some(u.clone());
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

    // Mandatory pre-packaging hard gate: verify PE64, DXBC shaders >= 14, and channel isolation
    let pe_report = verify_windows_release_pe_with_expected(
        &exe_path,
        channel,
        expected_manifest_url.as_deref(),
        expected_base_url.as_deref(),
    )?;
    println!(
        "PE gate passed [{}]: dxbc={} (vs={}, ps={}), manifests={:?}",
        pe_report.channel.label(),
        pe_report.dxbc_total,
        pe_report.dxbc_vertex,
        pe_report.dxbc_pixel,
        pe_report.latest_json_urls
    );

    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let version = dbt::core::updater::CURRENT_VERSION;
    let zip_path = out_dir.join(format!("DBT-v{version}-win64-portable.zip"));
    let file = File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let exe_bytes = fs::read(&exe_path).map_err(|e| e.to_string())?;
    const MAX_EXE_BYTES: usize = 64 * 1024 * 1024;
    if exe_bytes.len() >= MAX_EXE_BYTES {
        return Err(format!(
            "dbt.exe exceeds 64 MB single-binary limit ({:.2} MB)",
            exe_bytes.len() as f64 / (1024.0 * 1024.0)
        ));
    }
    zip.start_file("DBT/dbt.exe", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(&exe_bytes).map_err(|e| e.to_string())?;

    for fname in ["README.md", "THIRD_PARTY_NOTICES.md", "LICENSE", "LICENSE-APACHE"] {
        let fpath = root.join(fname);
        if !fpath.is_file() {
            return Err(format!("Required release notice file missing: {}", fpath.display()));
        }
        let bytes = fs::read(&fpath).map_err(|e| e.to_string())?;
        zip.start_file(format!("DBT/{fname}"), opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
    }

    // Bundle offline PP-OCRv6 models (`models/` 5 files: 3 model weights + NOTICE.md + LICENSE-APACHE)
    let models_dir = std::env::var("DBT_MODELS_DIR")
        .or_else(|_| std::env::var("FULCRUM_MODELS_DIR"))
        .ok()
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| root.join("models"));
    for mfile in dbt::core::midway::models_sync::ALLOWED_MODEL_FILES {
        let mpath = match mfile {
            "NOTICE.md" => root.join("assets").join("models_NOTICE.md"),
            "LICENSE-APACHE" => root.join("LICENSE-APACHE"),
            _ => models_dir.join(mfile),
        };
        if !mpath.is_file() {
            return Err(format!(
                "Required PP-OCRv6 model file missing: {} (set DBT_MODELS_DIR if needed)",
                mpath.display()
            ));
        }
        let bytes = fs::read(&mpath).map_err(|e| e.to_string())?;
        zip.start_file(format!("DBT/models/{mfile}"), opts)
            .map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
    }

    zip.finish().map_err(|e| e.to_string())?;
    let exe_mb = exe_bytes.len() as f64 / (1024.0 * 1024.0);
    let mb = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0) as f64 / (1024.0 * 1024.0);
    println!(
        "Packaged portable release -> {} ({:.2} MB; dbt.exe = {:.2} MB, +4 PP-OCRv6 model files)",
        zip_path.display(),
        mb,
        exe_mb
    );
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

#[cfg(test)]
mod pe_gate_tests {
    use super::*;

    fn synthetic_dxbc(stage: DxbcShaderStage) -> Vec<u8> {
        let prog_type: u32 = match stage {
            DxbcShaderStage::Pixel => 0,
            DxbcShaderStage::Vertex => 1,
            DxbcShaderStage::Other(v) => v as u32,
        };
        let chunk_off: u32 = 36;
        let payload = [((prog_type << 16) | 0x0041).to_le_bytes(), [0u8; 4]].concat();
        let total_size: u32 = chunk_off + 8 + payload.len() as u32 + 24;
        let mut out = vec![0u8; total_size as usize];
        out[0..4].copy_from_slice(b"DXBC");
        out[20..24].copy_from_slice(&1u32.to_le_bytes());
        out[24..28].copy_from_slice(&total_size.to_le_bytes());
        out[28..32].copy_from_slice(&1u32.to_le_bytes());
        out[32..36].copy_from_slice(&chunk_off.to_le_bytes());
        out[36..40].copy_from_slice(b"SHEX");
        out[40..44].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        out[44..44 + payload.len()].copy_from_slice(&payload);
        out
    }

    fn synthetic_pe64(dxbc_pairs: usize, extra_strings: &[&str]) -> Vec<u8> {
        let mut body = Vec::new();
        for _ in 0..dxbc_pairs {
            body.extend_from_slice(&synthetic_dxbc(DxbcShaderStage::Vertex));
            body.extend_from_slice(&synthetic_dxbc(DxbcShaderStage::Pixel));
        }
        for s in extra_strings {
            body.extend_from_slice(s.as_bytes());
            body.push(0);
        }
        let mut pe = vec![0u8; 0x100 + body.len()];
        pe[0] = b'M';
        pe[1] = b'Z';
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[0x80 + 24..0x80 + 26].copy_from_slice(&0x020Bu16.to_le_bytes());
        pe[0x100..].copy_from_slice(&body);
        pe
    }

    #[test]
    fn pe_gate_accepts_healthy_github_and_cos_builds_and_blocks_cross_channel_contamination() {
        let gh_pe = synthetic_pe64(
            8,
            &[
                GITHUB_OPEN_SOURCE_MANIFEST_URL,
                GITHUB_OPEN_SOURCE_UPDATE_BASE_URL,
            ],
        );
        let cos_manifest = "https://cdn.example.invalid/dbt/latest.json";
        let cos_base = "https://cdn.example.invalid/dbt/";
        let cos_models = "https://cdn.example.invalid/dbt/midway-models-v1.zip";
        let cos_pe = synthetic_pe64(8, &[cos_manifest, cos_base, cos_models]);

        // Healthy channel matches pass
        let gh_rep = verify_windows_release_pe_bytes(&gh_pe, ReleaseChannel::GitHub, None, None, None)
            .expect("healthy GitHub PE must pass");
        assert_eq!(gh_rep.dxbc_total, 16);

        let cos_rep = verify_windows_release_pe_bytes(
            &cos_pe,
            ReleaseChannel::Cos,
            Some(cos_manifest),
            Some(cos_base),
            Some(cos_models),
        )
        .expect("healthy COS PE must pass");
        assert_eq!(cos_rep.dxbc_total, 16);

        // Cross-channel swaps MUST fail hard
        assert!(
            verify_windows_release_pe_bytes(&gh_pe, ReleaseChannel::Cos, Some(cos_manifest), Some(cos_base), None)
                .is_err(),
            "GitHub binary must NEVER pass COS gate"
        );
        assert!(
            verify_windows_release_pe_bytes(&cos_pe, ReleaseChannel::GitHub, None, None, None)
                .is_err(),
            "COS binary must NEVER pass GitHub gate"
        );

        // Private myqcloud leak inside GitHub binary MUST fail
        let leaked_gh = synthetic_pe64(
            8,
            &[
                GITHUB_OPEN_SOURCE_MANIFEST_URL,
                GITHUB_OPEN_SOURCE_UPDATE_BASE_URL,
                "https://bucket.cos.ap-guangzhou.myqcloud.com/dbt/",
            ],
        );
        assert!(
            verify_windows_release_pe_bytes(&leaked_gh, ReleaseChannel::GitHub, None, None, None)
                .is_err()
        );
    }

    #[test]
    fn pe_gate_rejects_zero_shader_sentinel_and_insufficient_dxbc() {
        let zero_shader_pe = synthetic_pe64(
            8,
            &[
                GITHUB_OPEN_SOURCE_MANIFEST_URL,
                GITHUB_OPEN_SOURCE_UPDATE_BASE_URL,
                "gpui_renderer_d3d11 was built without compiled shaders; see build.rs",
            ],
        );
        let err = verify_windows_release_pe_bytes(
            &zero_shader_pe,
            ReleaseChannel::GitHub,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(err.contains("empty-shader"), "unexpected error: {err}");

        let too_few_dxbc = synthetic_pe64(
            6,
            &[
                GITHUB_OPEN_SOURCE_MANIFEST_URL,
                GITHUB_OPEN_SOURCE_UPDATE_BASE_URL,
            ],
        );
        assert!(
            verify_windows_release_pe_bytes(&too_few_dxbc, ReleaseChannel::GitHub, None, None, None)
                .is_err()
        );

        // Non-PE header rejected
        let mut not_pe = vec![0x90u8; 256];
        not_pe[0..2].copy_from_slice(b"PK");
        assert!(
            verify_windows_release_pe_bytes(&not_pe, ReleaseChannel::GitHub, None, None, None)
                .is_err()
        );
    }
}
