//! Pure-Rust offscreen visual verification sheet renderer for Fulcrum v0.2.5.
//! Uses the real baked `assets/midway_data.json`, `assets/midway_items.bin`, `assets/hero_portraits.bin`,
//! `assets/meta_matrix.json`, `assets/icon.png`, and system CJK TrueType font via `fontdue`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use fontdue::{Font, FontSettings};
use fulcrum::core::atlas::PortraitAtlas;
use fulcrum::core::midway::data::{ItemCategory, MidwayDb};
use fulcrum::core::midway::recipe::CraftNode;
use fulcrum::core::midway::recommend::{
    format_win_points, item_matches_other_category, rounded_win_points_tenths, OtherCategory,
    RecommendedItem, RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD,
};
use fulcrum::core::midway::{search_midway_heroes, MidwaySession};
use fulcrum::core::model::{AppMode, HeroDb};
use fulcrum::core::ui_nav::TopBarLayout;
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};

const FONT_PATHS: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/Library/Fonts/Arial Unicode.ttf",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
];

struct Canvas {
    img: RgbaImage,
    font: Font,
    glyph_cache: HashMap<(char, u32), (fontdue::Metrics, Vec<u8>)>,
}

impl Canvas {
    fn new(w: u32, h: u32, bg: Rgba<u8>) -> Result<Self, String> {
        let font_bytes = FONT_PATHS
            .iter()
            .find_map(|p| std::fs::read(p).ok())
            .ok_or_else(|| "No CJK TrueType font found on macOS".to_string())?;
        let font = Font::from_bytes(font_bytes, FontSettings::default())
            .map_err(|e| format!("fontdue failed to parse font: {e}"))?;
        let img = RgbaImage::from_pixel(w, h, bg);
        Ok(Self {
            img,
            font,
            glyph_cache: HashMap::new(),
        })
    }

    #[inline]
    fn blend_px(&mut self, x: i32, y: i32, col: Rgba<u8>) {
        if x < 0 || y < 0 || x >= self.img.width() as i32 || y >= self.img.height() as i32 {
            return;
        }
        let a = col[3] as u32;
        if a == 0 {
            return;
        }
        let dst = self.img.get_pixel_mut(x as u32, y as u32);
        if a == 255 {
            *dst = col;
            return;
        }
        let inv = 255 - a;
        dst[0] = ((col[0] as u32 * a + dst[0] as u32 * inv) / 255) as u8;
        dst[1] = ((col[1] as u32 * a + dst[1] as u32 * inv) / 255) as u8;
        dst[2] = ((col[2] as u32 * a + dst[2] as u32 * inv) / 255) as u8;
        dst[3] = 255;
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, col: Rgba<u8>) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.img.width() as i32);
        let y1 = (y + h).min(self.img.height() as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_px(px, py, col);
            }
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, col: Rgba<u8>) {
        self.fill_rect(x, y, w, t, col);
        self.fill_rect(x, y + h - t, w, t, col);
        self.fill_rect(x, y, t, h, col);
        self.fill_rect(x + w - t, y, t, h, col);
    }

    fn blit_rgba(&mut self, src: &RgbaImage, dst_x: i32, dst_y: i32, dst_w: u32, dst_h: u32) {
        let resized =
            DynamicImage::ImageRgba8(src.clone()).resize_exact(dst_w, dst_h, FilterType::Triangle);
        let rgba = resized.to_rgba8();
        for py in 0..dst_h {
            for px in 0..dst_w {
                self.blend_px(dst_x + px as i32, dst_y + py as i32, *rgba.get_pixel(px, py));
            }
        }
    }

    fn measure_text(&mut self, text: &str, px: f32) -> f32 {
        let key_sz = (px * 10.0).round() as u32;
        let mut w = 0.0f32;
        for ch in text.chars() {
            let (m, _) = self
                .glyph_cache
                .entry((ch, key_sz))
                .or_insert_with(|| self.font.rasterize(ch, px));
            w += m.advance_width;
        }
        w
    }

    fn draw_text_clipped(&mut self, text: &str, x: i32, y: i32, max_w: i32, px: f32, col: Rgba<u8>) {
        let key_sz = (px * 10.0).round() as u32;
        let baseline = y as f32 + px * 0.86;
        let mut pen_x = x as f32;
        let limit_x = (x + max_w) as f32;

        for ch in text.chars() {
            let (metrics, bitmap) = self
                .glyph_cache
                .entry((ch, key_sz))
                .or_insert_with(|| self.font.rasterize(ch, px))
                .clone();

            if pen_x + metrics.advance_width > limit_x + 2.0 {
                break;
            }
            let gx = (pen_x + metrics.xmin as f32).round() as i32;
            let gy = (baseline - metrics.ymin as f32 - metrics.height as f32).round() as i32;
            for row in 0..metrics.height {
                for col_i in 0..metrics.width {
                    let cov = bitmap[row * metrics.width + col_i];
                    if cov > 0 {
                        let a = ((cov as u32 * col[3] as u32) / 255) as u8;
                        self.blend_px(
                            gx + col_i as i32,
                            gy + row as i32,
                            Rgba([col[0], col[1], col[2], a]),
                        );
                    }
                }
            }
            pen_x += metrics.advance_width;
        }
    }

    fn draw_text_centered(&mut self, text: &str, x: i32, y: i32, w: i32, h: i32, px: f32, col: Rgba<u8>) {
        let tw = self.measure_text(text, px);
        let tx = x + ((w as f32 - tw) * 0.5).round().max(2.0) as i32;
        let ty = y + ((h as f32 - px) * 0.5).round() as i32 - 1;
        self.draw_text_clipped(text, tx, ty, w - 4, px, col);
    }

    fn draw_text_right(&mut self, text: &str, right_x: i32, y: i32, px: f32, col: Rgba<u8>) {
        let tw = self.measure_text(text, px);
        let tx = right_x - tw.round() as i32;
        self.draw_text_clipped(text, tx, y, tw.ceil() as i32 + 4, px, col);
    }
}

fn decode_atlas_image(atlas: &PortraitAtlas<'_>, id: u16) -> Option<RgbaImage> {
    let bytes = atlas.get(id)?;
    image::load_from_memory(bytes).ok().map(|im| im.to_rgba8())
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 1 {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    } else {
        s.chars().take(max_chars).collect()
    }
}

// Unified Forged-Iron & Weathered-Bronze Theme (mirrors `src/platform/ui_chrome.rs`)
const C_BG_OUTER: Rgba<u8> = Rgba([8, 10, 13, 255]);
const C_BG_OBSIDIAN: Rgba<u8> = Rgba([11, 13, 16, 255]);
const C_SLATE_1: Rgba<u8> = Rgba([19, 22, 28, 255]);
const C_SLATE_2: Rgba<u8> = Rgba([27, 31, 39, 255]);
const C_WELL: Rgba<u8> = Rgba([14, 17, 22, 255]);

const C_BRONZE: Rgba<u8> = Rgba([190, 156, 90, 255]);
const C_BRONZE_DIM: Rgba<u8> = Rgba([114, 93, 55, 255]);
const C_BRONZE_DARK: Rgba<u8> = Rgba([59, 49, 32, 255]);
const C_BRONZE_WELL: Rgba<u8> = Rgba([36, 30, 20, 255]);

const C_ANTIQUE: Rgba<u8> = Rgba([188, 126, 242, 255]);
const C_ANTIQUE_WELL: Rgba<u8> = Rgba([38, 22, 54, 255]);

const C_TEAL: Rgba<u8> = Rgba([58, 198, 176, 255]);

const C_WIN_POS: Rgba<u8> = Rgba([82, 178, 120, 255]);
const C_WIN_NEG: Rgba<u8> = Rgba([196, 85, 78, 255]);
const C_AMBER: Rgba<u8> = Rgba([224, 166, 82, 255]);
const C_IVORY: Rgba<u8> = Rgba([232, 226, 212, 255]);
const C_ASH: Rgba<u8> = Rgba([158, 152, 140, 255]);
const C_IRON: Rgba<u8> = Rgba([102, 99, 92, 255]);

pub fn cmd_render_fix_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    cmd_render_midway_verify(repo_root, args)
}

pub fn cmd_render_midway_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use fulcrum::core::midway::mom::build::Ctx;
    use fulcrum::core::midway::mom_engine::{build_mom_overlay_scene, MomVisionEngine};
    use fulcrum::core::midway::mom_place::Shot;
    use fulcrum::core::midway::recommend::recommend_hero_picks_with_ids;
    use fulcrum::core::midway::shop::HighlightKind;
    use std::collections::HashMap;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/rin/.rin/work/fulcrum-v025-verify.png"));

    let assets = repo_root.join("assets");
    let midway_bytes = std::fs::read(assets.join("midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let items_bin = std::fs::read(assets.join("midway_items.bin"))
        .map_err(|e| format!("read midway_items.bin: {e}"))?;
    let heroes_bin = std::fs::read(assets.join("hero_portraits.bin"))
        .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
    let meta_bytes = std::fs::read(assets.join("meta_matrix.json"))
        .map_err(|e| format!("read meta_matrix.json: {e}"))?;
    let brand_icon = image::open(assets.join("icon.png"))
        .map_err(|e| format!("open assets/icon.png: {e}"))?
        .to_rgba8();

    let db = MidwayDb::from_json(&midway_bytes)?;
    let hero_db = HeroDb::from_json(&meta_bytes)?;
    let item_atlas = PortraitAtlas::parse(&items_bin)?;
    let hero_atlas = PortraitAtlas::parse(&heroes_bin)?;

    // Panel 1: Mode 2 Hoodwink (`★物理`), 11:8 icons (`36×26`), Core (`守卫之眼`/`黯灭`), Utility (`撒旦之邪力`),
    // ZERO `望远镜`, ZERO `[过渡]`, ZERO `单英雄最高胜率`, scrollbar, `[⚙]` Settings Popover open + `184×32` strip preview.
    let mut sess_p1 = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_p1.select_hero(&db, "npc_dota_hero_hoodwink");

    // Panel 2: Mode 2 `贝克斯` (real Valve portrait) + 31-Hero Picker grid + Window 2 `推荐英雄` cards
    let mut sess_p2 = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_p2.select_hero(&db, "npc_dota_hero_bex");
    let pick_recs: Vec<_> = recommend_hero_picks_with_ids(
        &db,
        &[
            "npc_dota_hero_hoodwink".to_string(),
            "npc_dota_hero_sniper".to_string(),
        ],
        &[],
        |npc| hero_db.hero_id_by_npc(npc).unwrap_or(0),
    )
    .into_iter()
    .take(3)
    .collect();

    // Panel 3: Real 4K Chinese Shop & Crumpy overlay verification composite via ported MomVisionEngine + PP-OCRv6
    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from("/Users/rin/.rin/Projects/midway-of-madness-cn/src/app/res/linux")
        });
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let shop_4k_path = Path::new(
        "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1586639284524290170/input/0-image.png",
    );
    let crumpy_4k_path = Path::new(
        "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1586638717731479665/input/0-image.png",
    );

    let shop_rgba = image::open(shop_4k_path)
        .map_err(|e| format!("open shop 4k: {e}"))?
        .to_rgba8();
    let shop_shot = Shot::from_rgba_scaled(shop_rgba.width(), shop_rgba.height(), shop_rgba.as_raw(), 0);
    let shop_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 1,
        round: 2,
        bag: vec![],
        gold: 947,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let shop_analysis = engine.analyze_shot(&shop_shot, &shop_ctx, 1.0)?;
    let shop_board = fulcrum::core::midway::recommend::build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        fulcrum::core::midway::data::Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let shop_scene = build_mom_overlay_scene(&shop_analysis, &db, &shop_board, &[], 947, 0, None);

    let crumpy_rgba = image::open(crumpy_4k_path)
        .map_err(|e| format!("open crumpy 4k: {e}"))?
        .to_rgba8();
    let crumpy_shot =
        Shot::from_rgba_scaled(crumpy_rgba.width(), crumpy_rgba.height(), crumpy_rgba.as_raw(), 0);
    let crumpy_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 1,
        round: 1,
        bag: vec![],
        gold: 0,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let crumpy_analysis = engine.analyze_shot(&crumpy_shot, &crumpy_ctx, 1.0)?;

    // Sheet size: 1620 × 860 (strictly <= 1800px wide!)
    let sheet_w = 1620u32;
    let sheet_h = 860u32;
    let mut canvas = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    canvas.draw_text_clipped(
        "Fulcrum v0.2.5 Visual Verification · 11:8 Icons · Settings & 184×32 Strip · Bex Official Portrait · Real 4K PP-OCRv6 Overlay",
        20,
        14,
        1580,
        16.0,
        C_BRONZE,
    );

    // Panel 1 (left, x=20)
    canvas.draw_text_clipped(
        "(1) Mode 2 奶绿 ★物理 · 36×26 图标 · [⚙]设置弹窗 · 184×32 收起条",
        20,
        38,
        460,
        12.0,
        C_ASH,
    );
    draw_mode2_panel(
        &mut canvas,
        20,
        58,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess_p1,
        false,
        false,
        true,
    );
    canvas.draw_text_clipped(
        "184×32 超极简收起条（仅 [穿透] + [展开]，穿透态双按钮跟随）",
        20,
        674,
        460,
        11.0,
        C_ASH,
    );
    draw_collapsed_capsule(&mut canvas, 20, 696, &brand_icon, false);
    draw_collapsed_capsule(&mut canvas, 224, 696, &brand_icon, true);

    // Panel 2 (middle, x=504)
    canvas.draw_text_clipped(
        "(2) Mode 2 贝克斯官方头像 · 31 英雄网格 · Window 2 推荐英雄",
        504,
        38,
        460,
        12.0,
        C_ASH,
    );
    draw_mode2_panel(
        &mut canvas,
        504,
        58,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess_p2,
        true,
        false,
        false,
    );
    canvas.draw_text_clipped("Window 2 选人阶段「推荐英雄」卡片预览", 504, 674, 460, 11.0, C_ASH);
    let mut py = 696;
    for rec in &pick_recs {
        draw_hero_pick_card(&mut canvas, 504, py, 460, rec, &hero_db, &hero_atlas);
        py += 50;
    }

    // Panel 3 (right, x=988, w=612)
    canvas.draw_text_clipped(
        "(3) 真实 4K 中文截图 PP-OCRv6 + MomVisionEngine 叠加高亮实测",
        988,
        38,
        612,
        12.0,
        C_ASH,
    );

    // Panel 3a: Shop 4K composite (612 × 344)
    let p3x: i32 = 988;
    let p3y: i32 = 58;
    let p3w: i32 = 612;
    let p3h: i32 = 344;
    canvas.blit_rgba(&shop_rgba, p3x, p3y, p3w as u32, p3h as u32);
    canvas.stroke_rect(p3x, p3y, p3w, p3h, 1, C_BRONZE_DIM);
    for b in &shop_scene.boxes {
        let bx = p3x + (b.rect.x * p3w as f32).round() as i32;
        let by = p3y + (b.rect.y * p3h as f32).round() as i32;
        let bw = (b.rect.w * p3w as f32).round().max(16.0) as i32;
        let bh = (b.rect.h * p3h as f32).round().max(14.0) as i32;
        let col = match b.kind {
            HighlightKind::TargetFinished => {
                if b.is_antique { C_ANTIQUE } else { C_BRONZE }
            }
            HighlightKind::TargetPart => C_TEAL,
            HighlightKind::HighValueAugment => Rgba([167, 139, 250, 255]),
            HighlightKind::SuggestPin | HighlightKind::EarlyFiller => C_AMBER,
        };
        canvas.stroke_rect(bx, by, bw, bh, 2, col);
        let pill_w = ((b.label_zh.chars().count() as i32) * 9 + 12).clamp(48, 128);
        let pill_y = (by - 15).max(p3y + 2);
        canvas.fill_rect(bx, pill_y, pill_w, 14, Rgba([14, 17, 23, 240]));
        canvas.stroke_rect(bx, pill_y, pill_w, 14, 1, col);
        canvas.draw_text_centered(&b.label_zh, bx, pill_y, pill_w, 14, 9.0, col);
    }
    let shop_status = format!(
        "Shop 4K: cols={} offers={} unread={} boxes={} in_combat={} souv={:?}",
        shop_analysis.shop.cols.len(),
        shop_analysis.shop.offers.len(),
        shop_analysis.shop.unread,
        shop_scene.boxes.len(),
        shop_analysis.in_combat,
        shop_analysis.souvenirs,
    );
    canvas.fill_rect(p3x, p3y + p3h - 20, p3w, 20, Rgba([11, 13, 16, 225]));
    canvas.draw_text_clipped(&shop_status, p3x + 6, p3y + p3h - 16, p3w - 12, 9.5, C_WIN_POS);

    // Panel 3b: Crumpy 4K composite (612 × 344)
    let p3b_y: i32 = p3y + p3h + 18;
    canvas.blit_rgba(&crumpy_rgba, p3x, p3b_y, p3w as u32, p3h as u32);
    canvas.stroke_rect(p3x, p3b_y, p3w, p3h, 1, C_BRONZE_DIM);
    if let Some(ref reward) = crumpy_analysis.reward {
        let mut xs_px: Vec<i32> = reward
            .cards
            .iter()
            .map(|c| p3x + (c.x * p3w as f32).round() as i32)
            .collect();
        xs_px.sort_unstable();
        let min_gap = xs_px
            .windows(2)
            .map(|w| w[1] - w[0])
            .min()
            .unwrap_or(120);
        let max_pill_w = (min_gap - 10).clamp(76, 92);
        let max_win_w = (min_gap + 10).clamp(106, 118);

        for (idx, card) in reward.cards.iter().enumerate() {
            let cx = p3x + (card.x * p3w as f32).round() as i32;
            let ay = p3b_y + (card.y * p3h as f32).round() as i32;
            let is_win = reward.pick_idx == Some(idx);
            let delta = if card.win_delta >= 0.0 {
                format!("+{:.1}%", card.win_delta)
            } else {
                format!("{:.1}%", card.win_delta)
            };
            let short_why = card.why_zh.replace(" 局数据", "局").replace("局数据", "局");
            if is_win {
                let cw = max_win_w;
                let ch = 32;
                let lx = (cx - cw / 2).clamp(p3x + 4, p3x + p3w - cw - 4);
                // Elevate winner card above normal pills so adjacent labels have clean horizontal & vertical separation.
                let ty = (ay - ch - 26).max(p3b_y + 4);
                canvas.fill_rect(lx, ty, cw, ch, Rgba([18, 22, 30, 242]));
                canvas.stroke_rect(lx, ty, cw, ch, 2, Rgba([62, 142, 99, 255]));
                canvas.draw_text_clipped(
                    &format!("选这个 {delta}"),
                    lx + 6,
                    ty + 3,
                    cw - 12,
                    9.5,
                    Rgba([74, 222, 128, 255]),
                );
                canvas.draw_text_clipped(
                    &format!("{} · {short_why}", card.name_zh),
                    lx + 6,
                    ty + 17,
                    cw - 12,
                    8.2,
                    C_IVORY,
                );
            } else {
                let pw = max_pill_w;
                let ph = 18;
                let lx = (cx - pw / 2).clamp(p3x + 4, p3x + p3w - pw - 4);
                let ty = (ay - ph - 4).max(p3b_y + 4);
                canvas.fill_rect(lx, ty, pw, ph, Rgba([18, 22, 30, 232]));
                canvas.stroke_rect(lx, ty, pw, ph, 1, C_BRONZE_DIM);
                canvas.draw_text_centered(
                    &format!("{delta} · {short_why}"),
                    lx,
                    ty,
                    pw,
                    ph,
                    8.0,
                    if card.win_delta < 0.0 { C_WIN_NEG } else { C_ASH },
                );
            }
        }
    }
    let crumpy_status = format!(
        "Crumpy 4K: reward={} pick={:?} in_combat={}",
        crumpy_analysis
            .reward
            .as_ref()
            .map(|r| r.npc_zh.as_str())
            .unwrap_or("none"),
        crumpy_analysis
            .reward
            .as_ref()
            .and_then(|r| r.pick_idx.and_then(|i| r.cards.get(i)))
            .map(|c| c.name_zh.as_str()),
        crumpy_analysis.in_combat,
    );
    canvas.fill_rect(p3x, p3b_y + p3h - 20, p3w, 20, Rgba([11, 13, 16, 225]));
    canvas.draw_text_clipped(&crumpy_status, p3x + 6, p3b_y + p3h - 16, p3w - 12, 9.5, C_WIN_POS);

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    canvas
        .img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.2.5 verification sheet: {} ({}x{})",
        out_path.display(),
        sheet_w,
        sheet_h
    );
    Ok(())
}

fn draw_segmented_bar(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    labels: &[&str],
    active_idx: usize,
    px: f32,
) {
    let n = labels.len().max(1) as i32;
    let seg_w = w / n;
    c.fill_rect(x, y, w, h, C_SLATE_2);
    for (i, &lbl) in labels.iter().enumerate() {
        let sx = x + (i as i32) * seg_w;
        let sw = if i + 1 == labels.len() { x + w - sx } else { seg_w };
        let is_act = i == active_idx;
        if is_act {
            c.fill_rect(sx + 1, y + 1, sw - 2, h - 2, C_BRONZE_WELL);
        }
        if i > 0 {
            c.fill_rect(sx, y + 2, 1, h - 4, C_BRONZE_DARK);
        }
        c.draw_text_centered(lbl, sx, y, sw, h, px, if is_act { C_BRONZE } else { C_ASH });
    }
    c.stroke_rect(x, y, w, h, 1, C_BRONZE);
}

fn draw_unified_top_bar(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    mode: AppMode,
    status_lbl: &str,
    status_col: Rgba<u8>,
    status_bg: Rgba<u8>,
    status_bdr: Rgba<u8>,
) {
    let pw = 460;
    c.fill_rect(ox + 1, oy + 1, pw - 2, 35, C_SLATE_1);
    c.fill_rect(ox + 9, oy + 1, pw - 18, 2, C_BRONZE);
    c.fill_rect(ox + 1, oy + 36, pw - 2, 1, C_BRONZE_DARK);

    c.blit_rgba(brand_icon, ox + 12, oy + 9, 18, 18);
    c.draw_text_clipped("FULCRUM", ox + 36, oy + 11, 68, 12.5, C_IVORY);

    let tb = TopBarLayout::expanded(mode, false);
    if let Some(sr) = tb.sync_rect {
        let sx = ox + sr.left.round() as i32;
        let sy = oy + sr.top.round() as i32;
        let sw = sr.width().round() as i32;
        let sh = sr.height().round() as i32;
        c.fill_rect(sx, sy, sw, sh, status_bg);
        c.stroke_rect(sx, sy, sw, sh, 1, status_bdr);
        c.fill_rect(sx + 6, sy + 7, 5, 5, status_col);
        c.draw_text_clipped(status_lbl, sx + 15, sy + 4, sw - 17, 10.0, status_col);
    }

    if let Some(amr) = tb.btn_app_mode {
        draw_segmented_bar(
            c,
            ox + amr.left.round() as i32,
            oy + amr.top.round() as i32,
            amr.width().round() as i32,
            amr.height().round() as i32,
            &["BP", "迷乱"],
            if mode == AppMode::DraftBp { 0 } else { 1 },
            9.5,
        );
    }

    for (rect_opt, lbl, act) in [
        (tb.btn_click_through, "穿透", false),
        (tb.btn_pin, "置顶", true),
        (tb.btn_settings, "⚙", false),
        (Some(tb.btn_collapse), "—", false),
        (tb.btn_close, "×", false),
    ] {
        if let Some(r) = rect_opt {
            let bx = ox + r.left.round() as i32;
            let by = oy + r.top.round() as i32;
            let bw = r.width().round() as i32;
            let bh = r.height().round() as i32;
            c.fill_rect(bx, by, bw, bh, if act { C_BRONZE_WELL } else { C_SLATE_2 });
            c.stroke_rect(bx, by, bw, bh, 1, if act { C_BRONZE } else { C_BRONZE_DARK });
            c.draw_text_centered(lbl, bx, by, bw, bh, 9.5, if act { C_BRONZE } else { C_ASH });
        }
    }
}

fn draw_hero_portrait_or_monogram(
    c: &mut Canvas,
    hero_db: &HeroDb,
    hero_atlas: &PortraitAtlas<'_>,
    npc: &str,
    zh: &str,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) {
    if let Some(hid) = hero_db.hero_id_by_npc(npc) {
        if let Some(im) = decode_atlas_image(hero_atlas, hid) {
            c.blit_rgba(&im, x, y, w, h);
            c.stroke_rect(x, y, w as i32, h as i32, 1, C_BRONZE_DIM);
            return;
        }
    }
    c.fill_rect(x, y, w as i32, h as i32, C_BRONZE_WELL);
    c.stroke_rect(x, y, w as i32, h as i32, 1, C_BRONZE);
    let glyph: String = zh.chars().next().map(|ch| ch.to_string()).unwrap_or_else(|| "B".into());
    c.draw_text_centered(&glyph, x, y, w as i32, h as i32, (h as f32) * 0.52, C_BRONZE);
}

#[allow(clippy::too_many_arguments)]
fn draw_mode2_panel(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    db: &MidwayDb,
    hero_db: &HeroDb,
    item_atlas: &PortraitAtlas<'_>,
    hero_atlas: &PortraitAtlas<'_>,
    sess: &MidwaySession,
    hero_picker_open: bool,
    scroll_to_other: bool,
    settings_open: bool,
) {
    let pw = 460;
    let ph = 600;
    let pad = 12;

    c.fill_rect(ox, oy, pw, ph, C_BG_OBSIDIAN);
    draw_unified_top_bar(
        c,
        ox,
        oy,
        brand_icon,
        AppMode::Midway,
        "迷乱待机",
        C_IRON,
        C_SLATE_2,
        C_BRONZE_DARK,
    );

    // Compact Hero Strip (`y = 42..72`) — ZERO manual souvenir/aura toggles, ZERO fake `600 金`!
    let sel_x = ox + pad;
    let sel_y = oy + 42;
    c.fill_rect(sel_x, sel_y, 224, 30, if hero_picker_open { C_BRONZE_WELL } else { C_SLATE_1 });
    c.stroke_rect(sel_x, sel_y, 224, 30, 1, if hero_picker_open { C_BRONZE } else { C_BRONZE_DARK });
    let hzh = db.hero(&sess.hero_npc).map(|h| h.zh.as_str()).unwrap_or(&sess.hero_npc);
    draw_hero_portrait_or_monogram(c, hero_db, hero_atlas, &sess.hero_npc, hzh, sel_x + 4, sel_y + 2, 48, 27);
    c.draw_text_clipped(hzh, sel_x + 58, sel_y + 8, 136, 13.0, C_IVORY);
    c.draw_text_centered(
        if hero_picker_open { "▴" } else { "▾" },
        sel_x + 202,
        sel_y,
        18,
        30,
        12.0,
        if hero_picker_open { C_BRONZE } else { C_ASH },
    );

    if sess.live_match_active {
        c.draw_text_right(&format!("{} 金", sess.gold), ox + 444, sel_y + 8, 11.5, C_BRONZE);
    }

    // Archetype strip (`y = 78..100`) — ZERO `[过渡]` button, ZERO `单英雄最高胜率` subtitle!
    c.draw_text_clipped("流派", ox + pad, oy + 83, 26, 9.6, C_ASH);
    let avail = &sess.archetype_rec.available;
    let labels: Vec<String> = avail
        .iter()
        .map(|&a| {
            if a == sess.archetype_rec.recommended {
                format!("★{}", a.zh())
            } else {
                a.zh().to_string()
            }
        })
        .collect();
    let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
    let act_idx = avail.iter().position(|&a| a == sess.selected_archetype).unwrap_or(0);
    let seg_w = ((avail.len() as i32) * 58).clamp(58, 396);
    draw_segmented_bar(c, ox + 40, oy + 78, seg_w, 22, &label_refs, act_idx, 9.6);

    // Viewport (`y = 108..574`)
    let vp_top = oy + 108;
    let vp_bot = oy + 574;
    let mut cy = vp_top;

    if !scroll_to_other {
        c.draw_text_clipped("核心装", ox + 12, cy, 212, 10.0, C_BRONZE);
        c.draw_text_clipped("功能装", ox + 232, cy, 212, 10.0, C_TEAL);
        cy += 20;

        let rows = sess.board.core.len().max(sess.board.utility.len());
        for i in 0..rows {
            if cy + 42 > vp_bot {
                break;
            }
            let left = sess.board.core.get(i);
            let right = sess.board.utility.get(i);
            if let Some(rec) = left {
                draw_compact_card(c, ox + 12, cy, rec, sess, item_atlas);
            }
            if let Some(rec) = right {
                draw_compact_card(c, ox + 232, cy, rec, sess, item_atlas);
            }
            cy += 46;

            for opt in [left, right] {
                if let Some(rec) = opt {
                    if sess.expanded_items.contains(&rec.item_id) && cy + 70 < vp_bot {
                        cy = draw_drawer(c, ox + 12, cy, 432, rec, item_atlas);
                    }
                }
            }
        }

        if cy + 28 <= vp_bot {
            cy += 6;
            c.fill_rect(ox + 12, cy, 432, 26, C_SLATE_1);
            c.stroke_rect(ox + 12, cy, 432, 26, 1, C_BRONZE_DIM);
            c.draw_text_clipped(
                &format!("▸ 其他 ({})", sess.board.other.len()),
                ox + 20,
                cy + 7,
                400,
                10.0,
                C_BRONZE,
            );
        }
    } else {
        // Scrolled view showing `▾ 其他 (N)` + 5-category bar + 2-column compact grid
        c.fill_rect(ox + 12, cy, 432, 26, C_SLATE_1);
        c.stroke_rect(ox + 12, cy, 432, 26, 1, C_BRONZE_DIM);
        c.draw_text_clipped(
            &format!("▾ 其他 ({})", sess.board.other.len()),
            ox + 20,
            cy + 7,
            400,
            10.0,
            C_BRONZE,
        );
        cy += 30;

        let cat_labels = ["物理", "法系", "前排", "辅助", "功能"];
        let act_cat = OtherCategory::ALL
            .iter()
            .position(|&k| k == sess.other_category)
            .unwrap_or(0);
        draw_segmented_bar(c, ox + 12, cy, 432, 24, &cat_labels, act_cat, 9.6);
        cy += 28;

        let filtered: Vec<&RecommendedItem> = sess
            .board
            .other
            .iter()
            .filter(|rec| {
                db.item(&rec.item_id)
                    .is_some_and(|it| item_matches_other_category(db, it, sess.other_category))
            })
            .collect();

        for pair in filtered.chunks(2) {
            if cy + 46 > vp_bot {
                break;
            }
            if let Some(rec) = pair.first() {
                draw_compact_card(c, ox + 12, cy, rec, sess, item_atlas);
            }
            if let Some(rec) = pair.get(1) {
                draw_compact_card(c, ox + 232, cy, rec, sess, item_atlas);
            }
            cy += 50;
        }
    }

    // Slim scrollbar
    c.fill_rect(ox + 452, vp_top + 12, 3, 96, C_BRONZE_DIM);

    // Footer (`y = 576..600`)
    c.fill_rect(ox + 8, oy + 576, pw - 16, 1, C_BRONZE_DARK);
    c.draw_text_clipped("等待商店", ox + 12, oy + 581, 200, 9.8, C_IRON);

    // 31-Hero Visual Picker Popover (Panel c)
    if hero_picker_open {
        c.fill_rect(ox + 1, oy + 74, pw - 2, 502, Rgba([6, 8, 11, 195]));
        let pop_x = ox + 12;
        let pop_y = oy + 76;
        let pop_w = 436;
        let heroes = search_midway_heroes(db, "");
        let rows = heroes.len().div_ceil(6).clamp(1, 6) as i32;
        let pop_h = 8 + 26 + 8 + rows * 50 - 4 + 8;
        c.fill_rect(pop_x, pop_y, pop_w, pop_h, C_BG_OBSIDIAN);
        c.stroke_rect(pop_x, pop_y, pop_w, pop_h, 1, C_BRONZE);

        // Search input
        c.fill_rect(pop_x + 8, pop_y + 8, pop_w - 16, 26, C_SLATE_1);
        c.stroke_rect(pop_x + 8, pop_y + 8, pop_w - 16, 26, 1, C_BRONZE_DIM);
        c.draw_text_clipped("搜英雄", pop_x + 16, pop_y + 15, 200, 10.5, C_IRON);

        let gx0 = pop_x + 4;
        let gy0 = pop_y + 42;
        for (idx, h) in heroes.iter().enumerate() {
            let col = (idx % 6) as i32;
            let row = (idx / 6) as i32;
            let cx = gx0 + col * 72;
            let cy_cell = gy0 + row * 50;
            let is_cur = h.npc == sess.hero_npc;
            c.fill_rect(cx, cy_cell, 68, 46, if is_cur { C_BRONZE_WELL } else { C_SLATE_1 });
            c.stroke_rect(cx, cy_cell, 68, 46, 1, if is_cur { C_BRONZE } else { C_BRONZE_DARK });
            draw_hero_portrait_or_monogram(c, hero_db, hero_atlas, &h.npc, &h.zh, cx + 10, cy_cell + 3, 48, 27);
            let nm = truncate_chars(&h.zh, 5);
            c.draw_text_centered(&nm, cx + 2, cy_cell + 31, 64, 14, 9.0, if is_cur { C_BRONZE } else { C_IVORY });
        }
    }

    // Interactive draggable scrollbar preview along right edge
    c.fill_rect(ox + 452, oy + 114, 4, 130, C_BRONZE_DIM);

    if settings_open {
        draw_settings_popover_preview(c, ox + 220, oy + 40);
    }

    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DARK);
}

fn draw_compact_card(
    c: &mut Canvas,
    x: i32,
    y: i32,
    rec: &RecommendedItem,
    sess: &MidwaySession,
    item_atlas: &PortraitAtlas<'_>,
) {
    let w = 212;
    let h = 42;
    let is_ant = rec.category == ItemCategory::Antique;
    let is_exp = sess.expanded_items.contains(&rec.item_id);
    let bg = if rec.starred {
        C_BRONZE_WELL
    } else if is_ant {
        C_ANTIQUE_WELL
    } else {
        C_SLATE_1
    };
    let bdr = if rec.starred || is_exp {
        C_BRONZE
    } else if is_ant {
        C_ANTIQUE
    } else {
        C_BRONZE_DARK
    };
    c.fill_rect(x, y, w, h, bg);
    c.stroke_rect(x, y, w, h, 1, bdr);

    // Exact 11:8 (`36 × 26`) item icon
    if let Some(im) = decode_atlas_image(item_atlas, rec.icon_id) {
        c.blit_rgba(&im, x + 5, y + 8, 36, 26);
    } else {
        c.fill_rect(x + 5, y + 8, 36, 26, C_SLATE_2);
    }
    c.stroke_rect(x + 5, y + 8, 36, 26, 1, if is_ant { C_ANTIQUE } else { C_BRONZE_DIM });

    let nm = truncate_chars(&rec.zh, if is_ant { 6 } else { 8 });
    c.draw_text_clipped(&nm, x + 46, y + 5, if is_ant { 120 } else { 140 }, 11.0, C_IVORY);

    if is_ant {
        c.fill_rect(x + w - 40, y + 5, 16, 14, C_ANTIQUE_WELL);
        c.stroke_rect(x + w - 40, y + 5, 16, 14, 1, C_ANTIQUE);
        c.draw_text_centered("古", x + w - 40, y + 5, 16, 14, 9.0, C_ANTIQUE);
    }

    c.draw_text_centered(
        if rec.starred { "★" } else { "☆" },
        x + w - 22,
        y + 3,
        20,
        20,
        12.0,
        if rec.starred { C_BRONZE } else { C_IRON },
    );

    let tenths = rounded_win_points_tenths(rec.win_points);
    let wp_lbl = format_win_points(rec.win_points);
    let wp_col = if !rec.in_native_pool {
        C_ASH
    } else if tenths >= RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD {
        C_WIN_POS
    } else if tenths >= 0 {
        C_ASH
    } else {
        C_WIN_NEG
    };
    c.draw_text_clipped(&wp_lbl, x + 46, y + 23, 44, 10.0, wp_col);

    if !rec.in_native_pool {
        c.fill_rect(x + 90, y + 24, 24, 13, C_SLATE_2);
        c.stroke_rect(x + 90, y + 24, 24, 13, 1, C_BRONZE_DARK);
        c.draw_text_centered("他池", x + 90, y + 24, 24, 13, 8.5, C_IRON);
    }

    let (price_lbl, price_col) = if !sess.live_match_active {
        (format!("{}g", rec.cost), C_ASH)
    } else if rec.craft.completed {
        ("已有".to_string(), C_BRONZE)
    } else if rec.craft.remaining_gold_needed <= sess.gold {
        ("可合".to_string(), C_WIN_POS)
    } else {
        (format!("差 {}g", rec.craft.remaining_gold_needed - sess.gold), C_ASH)
    };
    c.draw_text_right(&price_lbl, x + w - 6, y + 23, 9.8, price_col);
}

fn count_rows(nodes: &[CraftNode]) -> usize {
    let mut n = 0;
    for node in nodes {
        n += 1;
        if !node.owned {
            n += count_rows(&node.children);
        }
    }
    n
}

fn draw_drawer(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    rec: &RecommendedItem,
    item_atlas: &PortraitAtlas<'_>,
) -> i32 {
    let rows = count_rows(&rec.craft.root.children);
    let h = 38 + (rows as i32) * 20 + 8;
    c.fill_rect(x, y, w, h, C_WELL);
    c.stroke_rect(x, y, w, h, 1, C_BRONZE_DIM);

    c.draw_text_clipped(&rec.zh, x + 8, y + 6, w - 104, 11.2, C_BRONZE);
    if rec.craft.variant_count > 1 {
        c.fill_rect(x + w - 76, y + 4, 68, 17, C_BRONZE_WELL);
        c.stroke_rect(x + w - 76, y + 4, 68, 17, 1, C_BRONZE);
        c.draw_text_centered(
            &format!("换配方 {}/{}", rec.craft.variant_index + 1, rec.craft.variant_count),
            x + w - 76,
            y + 4,
            68,
            17,
            9.0,
            C_BRONZE,
        );
    }
    c.draw_text_clipped(&rec.blurb_zh, x + 8, y + 22, w - 16, 10.0, C_ASH);

    let mut ty = y + 38;
    draw_craft_nodes(c, &rec.craft.root.children, x + 8, x + w - 8, &mut ty, 0, item_atlas);
    y + h + 4
}

fn draw_craft_nodes(
    c: &mut Canvas,
    nodes: &[CraftNode],
    left: i32,
    right: i32,
    ty: &mut i32,
    depth: usize,
    item_atlas: &PortraitAtlas<'_>,
) {
    let indent = left + (depth as i32) * 14;
    for node in nodes {
        let row_y = *ty;
        let prefix = if node.owned { "✓" } else if node.is_recipe_scroll { "卷" } else { "└" };
        c.draw_text_clipped(prefix, indent, row_y + 3, 14, 9.6, if node.owned { C_WIN_POS } else { C_IRON });
        let mut tx = indent + 15;
        if node.icon_id > 0 {
            if let Some(im) = decode_atlas_image(item_atlas, node.icon_id) {
                c.blit_rgba(&im, tx, row_y + 1, 22, 16);
            }
            tx += 26;
        }
        c.draw_text_clipped(&node.zh, tx, row_y + 3, (right - tx - 60).max(40), 9.6, if node.owned { C_IRON } else { C_IVORY });
        c.draw_text_right(
            &if node.owned { "已有".to_string() } else { format!("{}g", node.cost) },
            right - 2,
            row_y + 3,
            9.6,
            if node.owned { C_WIN_POS } else { C_BRONZE },
        );
        *ty += 20;
        if !node.owned && !node.children.is_empty() {
            draw_craft_nodes(c, &node.children, left, right, ty, depth + 1, item_atlas);
        }
    }
}

fn draw_settings_popover_preview(c: &mut Canvas, x: i32, y: i32) {
    let w = 228;
    let h = 192;
    c.fill_rect(x, y, w, h, C_BG_OBSIDIAN);
    c.stroke_rect(x, y, w, h, 1, C_BRONZE);
    c.draw_text_clipped("窗口透明度", x + 12, y + 17, 68, 10.0, C_ASH);
    draw_segmented_bar(c, x + 86, y + 12, 130, 22, &["标准", "轻透", "半透"], 0, 9.2);

    c.fill_rect(x + 12, y + 42, 204, 24, C_SLATE_1);
    c.stroke_rect(x + 12, y + 42, 204, 24, 1, C_BRONZE_DARK);
    c.draw_text_clipped("战斗自动收起", x + 20, y + 48, 120, 10.0, C_IVORY);
    c.draw_text_right("已开启", x + 208, y + 48, 9.5, C_WIN_POS);

    for (ry, lbl, right_lbl) in [
        (y + 72, "重置当前面板", ""),
        (y + 102, "刷新排位高分局数据", ""),
        (y + 132, "检查更新", "v0.2.5"),
    ] {
        c.fill_rect(x + 12, ry, 204, 24, C_SLATE_1);
        c.stroke_rect(x + 12, ry, 204, 24, 1, C_BRONZE_DARK);
        c.draw_text_clipped(lbl, x + 20, ry + 6, 140, 10.0, C_IVORY);
        if !right_lbl.is_empty() {
            c.draw_text_right(right_lbl, x + 208, ry + 6, 9.5, C_ASH);
        }
    }

    c.fill_rect(x + 12, y + 161, 204, 1, C_BRONZE_DARK);
    c.draw_text_clipped("显隐快捷键", x + 12, y + 168, 100, 9.5, C_ASH);
    c.draw_text_right("Alt+B", x + 216, y + 168, 9.5, C_BRONZE);
}

fn draw_hero_pick_card(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    rec: &fulcrum::core::midway::recommend::HeroPickRec,
    hero_db: &HeroDb,
    hero_atlas: &PortraitAtlas<'_>,
) {
    let h = 46;
    c.fill_rect(x, y, w, h, C_SLATE_1);
    c.stroke_rect(x, y, w, h, 1, C_BRONZE_DIM);
    draw_hero_portrait_or_monogram(c, hero_db, hero_atlas, &rec.hero_npc, &rec.zh, x + 8, y + 8, 52, 29);
    c.draw_text_clipped(&rec.zh, x + 68, y + 7, 140, 12.0, C_IVORY);
    c.fill_rect(x + 150, y + 7, 36, 15, C_BRONZE_WELL);
    c.stroke_rect(x + 150, y + 7, 36, 15, 1, C_BRONZE_DIM);
    c.draw_text_centered(rec.primary_archetype.zh(), x + 150, y + 7, 36, 15, 8.8, C_BRONZE);
    c.draw_text_clipped(&rec.reason_zh, x + 68, y + 26, 280, 9.8, C_ASH);
    let delta = if rec.win_delta >= 0.0 {
        format!("+{:.1}%", rec.win_delta)
    } else {
        format!("{:.1}%", rec.win_delta)
    };
    c.draw_text_right(&delta, x + w - 10, y + 15, 12.0, if rec.win_delta >= 0.0 { C_WIN_POS } else { C_WIN_NEG });
}

fn draw_collapsed_capsule(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    click_through: bool,
) {
    let w = 184;
    let h = 32;
    c.fill_rect(ox, oy, w, h, C_BG_OBSIDIAN);
    c.stroke_rect(ox, oy, w, h, 1, if click_through { C_BRONZE } else { C_BRONZE_DIM });
    c.blit_rgba(brand_icon, ox + 8, oy + 8, 16, 16);
    c.draw_text_clipped("FULCRUM", ox + 28, oy + 10, 66, 11.0, C_IVORY);

    // Strictly ONLY `[穿透]` (x=98, w=36) and `[展开]` (x=138, w=38) — ZERO `×`, ZERO other items!
    c.fill_rect(ox + 98, oy + 6, 36, 20, if click_through { C_BRONZE_WELL } else { C_SLATE_2 });
    c.stroke_rect(ox + 98, oy + 6, 36, 20, 1, if click_through { C_BRONZE } else { C_BRONZE_DARK });
    c.draw_text_centered("穿透", ox + 98, oy + 6, 36, 20, 9.5, if click_through { C_BRONZE } else { C_ASH });

    c.fill_rect(ox + 138, oy + 6, 38, 20, C_SLATE_2);
    c.stroke_rect(ox + 138, oy + 6, 38, 20, 1, C_BRONZE_DIM);
    c.draw_text_centered("展开", ox + 138, oy + 6, 38, 20, 9.5, C_IVORY);
}
