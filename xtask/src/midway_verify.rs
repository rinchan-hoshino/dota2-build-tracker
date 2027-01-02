//! Pure-Rust offscreen visual verification sheet renderer for Fulcrum v0.2.5.
//! Uses the real baked `assets/midway_data.json`, `assets/midway_items.bin`, `assets/hero_portraits.bin`,
//! `assets/meta_matrix.json`, `assets/icon.png`, and system CJK TrueType font via `fontdue`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use fontdue::{Font, FontSettings};
use dbt::core::atlas::PortraitAtlas;
use dbt::core::i18n::Language;
use dbt::core::midway::data::{ItemCategory, MidwayDb};
use dbt::core::midway::recipe::CraftNode;
use dbt::core::midway::recommend::{
    format_clear_share, format_kit_clear_share, format_share_int,
    item_matches_other_category, OtherCategory, RecommendedItem,
};
use dbt::core::midway::{search_midway_heroes, MidwaySession};
use dbt::core::model::{AppMode, HeroDb};
use dbt::core::ui_nav::TopBarLayout;
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};

fn default_models_dir() -> PathBuf {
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

    fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, thickness: f32, col: Rgba<u8>) {
        let half = thickness * 0.5;
        let r_in = (radius - half).max(0.0);
        let r_out = radius + half;
        let x0 = ((cx - r_out - 1.0).floor() as i32).max(0);
        let x1 = ((cx + r_out + 1.0).ceil() as i32).min(self.img.width() as i32 - 1);
        let y0 = ((cy - r_out - 1.0).floor() as i32).max(0);
        let y1 = ((cy + r_out + 1.0).ceil() as i32).min(self.img.height() as i32 - 1);
        for py in y0..=y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..=x1 {
                let dx = px as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist >= r_in - 0.7 && dist <= r_out + 0.7 {
                    let aa_in = (dist - (r_in - 0.7)).clamp(0.0, 1.0);
                    let aa_out = ((r_out + 0.7) - dist).clamp(0.0, 1.0);
                    let cov = aa_in.min(aa_out);
                    if cov > 0.01 {
                        let a = ((col[3] as f32) * cov).round().clamp(0.0, 255.0) as u8;
                        self.blend_px(px, py, Rgba([col[0], col[1], col[2], a]));
                    }
                }
            }
        }
    }

    /// Wrap text by character width and draw lines; returns number of lines drawn.
    #[allow(clippy::too_many_arguments)]
    fn draw_wrapped_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        max_w: i32,
        px: f32,
        line_h: i32,
        max_lines: usize,
        col: Rgba<u8>,
    ) -> usize {
        // Proper word-boundary + CJK kinsoku (避头点) wrapping with leading-space trimming.
        const NO_LINE_START: &[char] = &[
            '，', '。', '、', '：', '；', '！', '？', '）', '】', '》', '」', '』',
            ',', '.', ':', ';', '!', '?', ')', ']', '·',
        ];
        let is_cjk = |c: char| -> bool {
            ('\u{2E80}'..='\u{9FFF}').contains(&c)
                || ('\u{AC00}'..='\u{D7AF}').contains(&c)
                || ('\u{F900}'..='\u{FAFF}').contains(&c)
                || ('\u{FF00}'..='\u{FFEF}').contains(&c)
        };
        // Tokenize into indivisible units: ASCII/Cyrillic words or single CJK chars + attached trailing punctuation
        let chars: Vec<char> = text.chars().collect();
        let mut tokens: Vec<String> = Vec::new();
        let mut idx = 0;
        while idx < chars.len() {
            let c = chars[idx];
            if c == '\n' {
                tokens.push("\n".to_string());
                idx += 1;
            } else if c.is_whitespace() {
                tokens.push(" ".to_string());
                idx += 1;
            } else if is_cjk(c) {
                let mut tok = c.to_string();
                idx += 1;
                while idx < chars.len() && NO_LINE_START.contains(&chars[idx]) {
                    tok.push(chars[idx]);
                    idx += 1;
                }
                tokens.push(tok);
            } else {
                let mut tok = String::new();
                while idx < chars.len()
                    && !chars[idx].is_whitespace()
                    && chars[idx] != '\n'
                    && !is_cjk(chars[idx])
                {
                    tok.push(chars[idx]);
                    idx += 1;
                }
                tokens.push(tok);
            }
        }

        let key_sz = (px * 10.0).round() as u32;
        let measure_tok = |s: &str, font: &fontdue::Font, cache: &mut HashMap<(char, u32), (fontdue::Metrics, Vec<u8>)>| -> f32 {
            let mut w = 0.0f32;
            for ch in s.chars() {
                let (m, _) = cache
                    .entry((ch, key_sz))
                    .or_insert_with(|| font.rasterize(ch, px));
                w += m.advance_width;
            }
            w
        };

        let mut lines: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut cur_w = 0.0f32;
        for tok in tokens {
            if tok == "\n" {
                lines.push(cur.trim_end().to_string());
                cur.clear();
                cur_w = 0.0;
                if lines.len() >= max_lines {
                    break;
                }
                continue;
            }
            if cur.is_empty() && tok == " " {
                continue;
            }
            let tw = measure_tok(&tok, &self.font, &mut self.glyph_cache);
            if !cur.is_empty() && cur_w + tw > max_w as f32 {
                lines.push(cur.trim_end().to_string());
                cur.clear();
                cur_w = 0.0;
                if lines.len() >= max_lines {
                    break;
                }
                if tok == " " {
                    continue;
                }
            }
            cur.push_str(&tok);
            cur_w += tw;
        }
        if !cur.trim().is_empty() && lines.len() < max_lines {
            lines.push(cur.trim_end().to_string());
        }
        for (i, line) in lines.iter().enumerate() {
            self.draw_text_clipped(line, x, y + (i as i32) * line_h, max_w, px, col);
        }
        lines.len()
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_dashed_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        t: i32,
        dash: i32,
        gap: i32,
        col: Rgba<u8>,
    ) {
        let step = (dash + gap).max(2);
        let mut cx = x;
        while cx < x + w {
            let dw = dash.min(x + w - cx);
            self.fill_rect(cx, y, dw, t, col);
            self.fill_rect(cx, y + h - t, dw, t, col);
            cx += step;
        }
        let mut cy = y;
        while cy < y + h {
            let dh = dash.min(y + h - cy);
            self.fill_rect(x, cy, t, dh, col);
            self.fill_rect(x + w - t, cy, t, dh, col);
            cy += step;
        }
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

    #[allow(clippy::too_many_arguments)]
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
const C_IVORY: Rgba<u8> = Rgba([232, 226, 212, 255]);
const C_ASH: Rgba<u8> = Rgba([158, 152, 140, 255]);
const C_IRON: Rgba<u8> = Rgba([102, 99, 92, 255]);

pub fn cmd_render_fix_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    cmd_render_midway_verify(repo_root, args)
}

pub fn cmd_render_midway_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::{build_mom_overlay_scene, MomVisionEngine};
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::recommend::recommend_hero_picks_with_ids;
    use dbt::core::midway::shop::HighlightKind;
    use std::collections::HashMap;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/fulcrum-v025-verify.png"));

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
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let shop_4k_path = fixture_path("shop_4k.png");
    let crumpy_4k_path = fixture_path("crumpy_4k.png");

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
    let shop_board = dbt::core::midway::recommend::build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        dbt::core::midway::data::Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let shop_scene = build_mom_overlay_scene(&shop_analysis, &db, &shop_board, &[], 947, true, 0, None);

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
            HighlightKind::PrimaryBuy => Rgba([62, 224, 134, 255]),
            HighlightKind::SuggestPin => Rgba([186, 152, 255, 255]),
            HighlightKind::SuggestUnpin => Rgba([244, 174, 72, 255]),
            HighlightKind::ExtraPin => Rgba([255, 184, 48, 255]),
            HighlightKind::OverpricedPartWarn => Rgba([251, 146, 60, 255]),
        };
        canvas.stroke_rect(bx, by, bw, bh, 2, col);
        let lbl = dbt::core::i18n::format_overlay_tag(Language::ZhCn, &b.tag);
        let pill_w = ((lbl.chars().count() as i32) * 9 + 12).clamp(48, 128);
        let pill_y = (by - 15).max(p3y + 2);
        canvas.fill_rect(bx, pill_y, pill_w, 14, Rgba([14, 17, 23, 240]));
        canvas.stroke_rect(bx, pill_y, pill_w, 14, 1, col);
        canvas.draw_text_centered(&lbl, bx, pill_y, pill_w, 14, 9.0, col);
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
            let short_why = dbt::core::i18n::format_reward_reason(Language::ZhCn, &card.reason);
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

#[allow(clippy::too_many_arguments)]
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

#[allow(clippy::too_many_arguments)]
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
    c.draw_text_clipped("DBT", ox + 36, oy + 11, 68, 12.5, C_IVORY);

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

#[allow(clippy::too_many_arguments)]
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

            for rec in [left, right].into_iter().flatten() {
                if sess.expanded_items.contains(&rec.item_id) && cy + 70 < vp_bot {
                    cy = draw_drawer(c, ox + 12, cy, 432, rec, item_atlas);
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
                    .is_some_and(|it| item_matches_other_category(it, sess.other_category))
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

    let wp_lbl = format_clear_share(rec.clear_share, rec.clear_count);
    let wp_col = match rec.clear_share {
        Some(pct) if rec.clear_count > 0 && pct >= 20.0 => C_IVORY,
        Some(_) if rec.clear_count > 0 => C_ASH,
        _ => C_IRON,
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
        (y + 132, "检查更新", "v0.2.6"),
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
    rec: &dbt::core::midway::recommend::HeroPickRec,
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
    let share_lbl = format!("{:.1}%", rec.clear_share);
    c.draw_text_right(&share_lbl, x + w - 10, y + 15, 12.0, C_BRONZE);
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
    c.draw_text_clipped("DBT", ox + 28, oy + 10, 66, 11.0, C_IVORY);

    // Strictly ONLY `[穿透]` (x=98, w=36) and `[展开]` (x=138, w=38) — ZERO `×`, ZERO other items!
    c.fill_rect(ox + 98, oy + 6, 36, 20, if click_through { C_BRONZE_WELL } else { C_SLATE_2 });
    c.stroke_rect(ox + 98, oy + 6, 36, 20, 1, if click_through { C_BRONZE } else { C_BRONZE_DARK });
    c.draw_text_centered("穿透", ox + 98, oy + 6, 36, 20, 9.5, if click_through { C_BRONZE } else { C_ASH });

    c.fill_rect(ox + 138, oy + 6, 38, 20, C_SLATE_2);
    c.stroke_rect(ox + 138, oy + 6, 38, 20, 1, C_BRONZE_DIM);
    c.draw_text_centered("展开", ox + 138, oy + 6, 38, 20, 9.5, C_IVORY);
}

/// Faithfully mirror `src/platform/midway_overlay.rs::render_midway_overlay` onto a `Canvas`
/// in exact DIP space (`w_dip = client_w / scale`, `h_dip = client_h / scale`).
fn render_midway_overlay_exact(
    c: &mut Canvas,
    scene: &dbt::core::midway::shop::OverlayScene,
    client_w: u32,
    client_h: u32,
    scale: f32,
) {
    use dbt::core::midway::mom_place::{PixelRect, Place};
    use dbt::core::midway::shop::HighlightKind;

    let place = Place::of(PixelRect::new(0, 0, client_w as i32, client_h as i32));
    let w_dip = client_w as f32 / scale;
    let h_dip = client_h as f32 / scale;

    let gold_frame = Rgba([216, 183, 114, 245]);
    let gold_fill = Rgba([216, 183, 114, 28]);
    let pin_dash_frame = Rgba([196, 162, 98, 220]);
    let reroll_halo = Rgba([184, 151, 88, 235]);
    let reroll_wash = Rgba([184, 151, 88, 41]);
    let reward_card_bg = Rgba([18, 22, 30, 240]);
    let reward_pill_bg = Rgba([18, 22, 30, 225]);
    let emerald_border = Rgba([62, 142, 99, 245]);
    let emerald_text = Rgba([74, 222, 128, 255]);
    let bronze_muted_border = Rgba([91, 75, 48, 235]);
    let pill_bg = Rgba([14, 17, 23, 238]);
    let text_muted = Rgba([203, 210, 220, 245]);
    let text_crimson = Rgba([235, 118, 118, 245]);

    let format_delta = |v: f32| -> String {
        if v >= 0.0 {
            format!("+{v:.1}%")
        } else {
            format!("{v:.1}%")
        }
    };

    let bright_gold = Rgba([232, 197, 116, 250]);
    let bright_gold_wash = Rgba([232, 197, 116, 36]);
    let emerald_wash = Rgba([74, 222, 128, 30]);
    let dark_halo = Rgba([10, 12, 16, 205]);

    let draw_skill_hint = |c: &mut Canvas, hint: &dbt::core::midway::mom_engine::SkillUpHint| {
        if !hint.ready_now {
            return;
        }
        let Some((_icon_nr, plus_nr)) = dbt::core::midway::pregame::resolve_hud_skill_rects(
            &place,
            hint.slot_index,
            hint.total_slots,
            hint.is_ultimate_slot(),
            &scene.hud_plus_buttons,
        ) else {
            return;
        };
        let pl_b = (plus_nr.x * w_dip).round() as i32;
        let pt_b = (plus_nr.y * h_dip).round() as i32;
        let pw_b = (plus_nr.w * w_dip).round().max(12.0) as i32;
        let ph_b = (plus_nr.h * h_dip).round().max(8.0) as i32;
        c.fill_rect(pl_b - 1, pt_b - 1, pw_b + 2, ph_b + 2, bright_gold_wash);
        c.stroke_rect(pl_b - 2, pt_b - 2, pw_b + 4, ph_b + 4, 2, bright_gold);

        let skill_lbl = dbt::core::i18n::format_skill_up_label(
            dbt::core::i18n::Language::ZhCn,
            hint,
        );
        let pill_w = if hint.is_starred_prio { 64i32 } else { 50i32 };
        let pill_h = 18i32;
        let cx = pl_b + pw_b / 2;
        let pl = (cx - pill_w / 2).clamp(4, (w_dip as i32 - pill_w - 4).max(4));
        let pt = (pt_b - pill_h - 4).max(4);
        c.fill_rect(pl, pt, pill_w, pill_h, reward_card_bg);
        c.stroke_rect(pl, pt, pill_w, pill_h, 1, bright_gold);
        c.draw_text_centered(&skill_lbl, pl, pt, pill_w, pill_h, 10.0, bright_gold);
    };

    // 1. Reward / Visitor Overlay when shop is closed
    if !scene.shop_open {
        if let Some(ref reward) = scene.reward {
            if !reward.cards.is_empty() {
                if reward.skip {
                    let min_x = reward
                        .cards
                        .iter()
                        .map(|card| card.x * w_dip)
                        .fold(f32::INFINITY, f32::min);
                    let max_x = reward
                        .cards
                        .iter()
                        .map(|card| card.x * w_dip)
                        .fold(f32::NEG_INFINITY, f32::max);
                    let min_y = reward
                        .cards
                        .iter()
                        .map(|card| card.y * h_dip)
                        .fold(f32::INFINITY, f32::min);
                    let cx = (min_x + max_x) * 0.5;
                    let skip_lbl = reward
                        .banner
                        .map(|b| dbt::core::i18n::format_reward_banner(Language::ZhCn, b))
                        .unwrap_or_else(|| "建议跳过".to_string());
                    let cw = (skip_lbl.chars().count() as f32 * 11.5 + 36.0).clamp(220.0, 360.0);
                    let ch = 34.0f32;
                    let top_y = (min_y - 96.0 - ch).max(12.0);
                    let left = (cx - cw * 0.5).clamp(8.0, (w_dip - cw - 8.0).max(8.0));
                    let lx = left.round() as i32;
                    let ty = top_y.round() as i32;
                    let bw = cw.round() as i32;
                    let bh = ch.round() as i32;
                    c.fill_rect(lx, ty, bw, bh, reward_card_bg);
                    c.stroke_rect(lx, ty, bw, bh, 2, gold_frame);
                    c.draw_text_centered(&skip_lbl, lx, ty, bw, bh, 11.5, gold_frame);
                }

                let mut xs_dip: Vec<f32> = reward.cards.iter().map(|card| card.x * w_dip).collect();
                xs_dip.sort_by(|a, b| a.total_cmp(b));
                let min_spacing_dip = xs_dip
                    .windows(2)
                    .map(|w| w[1] - w[0])
                    .fold(f32::INFINITY, f32::min);
                let max_slot_w = if min_spacing_dip.is_finite() {
                    (min_spacing_dip - 10.0).max(80.0)
                } else {
                    (w_dip * 0.22).max(120.0)
                };

                for (idx, card) in reward.cards.iter().enumerate() {
                    let is_winner = reward.pick_idx == Some(idx);
                    let cx = card.x * w_dip;
                    let anchor_y = card.y * h_dip;
                    let col_cap = (card.card_w * w_dip - 8.0).max(80.0).min(max_slot_w);

                    let reason_txt =
                        dbt::core::i18n::format_reward_reason(Language::ZhCn, &card.reason);
                    if is_winner {
                        let line2_txt = if reason_txt.is_empty() {
                            card.name_zh.clone()
                        } else {
                            format!("{} · {reason_txt}", card.name_zh)
                        };
                        let max_win_w = col_cap.clamp(112.0, 240.0);
                        let est_w =
                            (line2_txt.chars().count() as f32 * 9.5 + 24.0).clamp(112.0, max_win_w);
                        let ch = 46.0f32;
                        let left = (cx - est_w * 0.5).clamp(8.0, (w_dip - est_w - 8.0).max(8.0));
                        let top = (anchor_y - 22.0 - ch).max(8.0);
                        let lx = left.round() as i32;
                        let ty = top.round() as i32;
                        let cw = est_w.round() as i32;
                        let ch_i = ch.round() as i32;

                        c.fill_rect(lx, ty, cw, ch_i, reward_card_bg);
                        c.stroke_rect(lx, ty, cw, ch_i, 2, emerald_border);

                        let delta_txt = format_delta(card.win_delta);
                        c.draw_text_centered("选这个", lx + 10, ty + 4, (cw / 2) - 8, 19, 11.5, emerald_text);
                        c.draw_text_centered(
                            &delta_txt,
                            lx + (cw / 2) - 2,
                            ty + 4,
                            (cw / 2) - 8,
                            19,
                            11.5,
                            gold_frame,
                        );
                        c.draw_text_centered(
                            &line2_txt,
                            lx + 8,
                            ty + 23,
                            cw - 16,
                            19,
                            10.0,
                            text_muted,
                        );
                    } else {
                        let delta_txt = format_delta(card.win_delta);
                        let pill_txt = if reason_txt.is_empty() {
                            delta_txt
                        } else {
                            format!("{delta_txt} · {reason_txt}")
                        };
                        let max_pill_w = col_cap.clamp(76.0, 180.0);
                        let pw =
                            (pill_txt.chars().count() as f32 * 8.0 + 18.0).clamp(76.0, max_pill_w);
                        let ph = 24.0f32;
                        let left = (cx - pw * 0.5).clamp(8.0, (w_dip - pw - 8.0).max(8.0));
                        let top = (anchor_y - 12.0 - ph).max(8.0);
                        let lx = left.round() as i32;
                        let ty = top.round() as i32;
                        let pw_i = pw.round() as i32;
                        let ph_i = ph.round() as i32;
                        c.fill_rect(lx, ty, pw_i, ph_i, reward_pill_bg);
                        c.stroke_rect(lx, ty, pw_i, ph_i, 1, bronze_muted_border);
                        let txt_col = if card.win_delta < 0.0 {
                            text_crimson
                        } else {
                            text_muted
                        };
                        c.draw_text_centered(&pill_txt, lx, ty, pw_i, ph_i, 10.0, txt_col);
                    }
                }
            }
            return;
        }
        if let Some(ref grid) = scene.hero_pick_grid {
            for badge in &grid.badges {
                let rl = (badge.rect.x * w_dip).round() as i32;
                let rt = (badge.rect.y * h_dip).round() as i32;
                let rw = (badge.rect.w * w_dip).round().max(10.0) as i32;
                let rh = (badge.rect.h * h_dip).round().max(10.0) as i32;
                let is_top1 = badge.rank == 1;
                let frame_col = if is_top1 { emerald_text } else { bright_gold };
                let wash_col = if is_top1 { emerald_wash } else { gold_fill };
                c.fill_rect(rl, rt, rw, rh, wash_col);
                c.stroke_rect(
                    rl - 2,
                    rt - 2,
                    rw + 4,
                    rh + 4,
                    if is_top1 { 3 } else { 2 },
                    frame_col,
                );
                let pill_w =
                    ((badge.badge_text.chars().count() as f32 * 7.8 + 12.0).clamp(52.0, 96.0))
                        .round() as i32;
                let pill_h = 18i32;
                let cx = rl + rw / 2;
                let pl = (cx - pill_w / 2).clamp(4, (w_dip as i32 - pill_w - 4).max(4));
                let pt = (rt - pill_h - 5).max(4);
                c.fill_rect(pl, pt, pill_w, pill_h, reward_card_bg);
                c.stroke_rect(pl, pt, pill_w, pill_h, 1, frame_col);
                c.draw_text_centered(&badge.badge_text, pl, pt, pill_w, pill_h, 10.5, frame_col);
            }
            return;
        }
        if let Some(ref tree) = scene.perk_tree {
            if !tree.steps.is_empty() {
                if tree.available_points > 0 {
                    let lbl = format!(
                        "剩余 {} 点 · 按 1→{} 顺序点亮",
                        tree.available_points,
                        tree.steps.len()
                    );
                    let pw = ((lbl.chars().count() as f32 * 9.5 + 24.0).clamp(180.0, 320.0))
                        .round() as i32;
                    let ph = 24i32;
                    let pl = ((w_dip as i32 - pw) / 2).max(8);
                    let pt = ((h_dip * 0.145).round() as i32).max(12);
                    c.fill_rect(pl, pt, pw, ph, reward_card_bg);
                    c.stroke_rect(pl, pt, pw, ph, 1, bright_gold);
                    c.draw_text_centered(&lbl, pl, pt, pw, ph, 10.5, bright_gold);
                }
                for step in &tree.steps {
                    let rl = step.rect.x * w_dip;
                    let rt = step.rect.y * h_dip;
                    let rw = step.rect.w * w_dip;
                    let rh = step.rect.h * h_dip;
                    let cx = rl + rw * 0.5;
                    let cy = rt + rh * 0.5;
                    let rad = (rw.min(rh) * 0.52).max(10.0);
                    c.stroke_circle(cx, cy, rad + 2.0, 2.0, dark_halo);
                    c.stroke_circle(cx, cy, rad, 2.6, bright_gold);
                    let bw = if step.order >= 10 { 20 } else { 16 };
                    let bh = 16;
                    let bx = (cx + rad * 0.42).round() as i32;
                    let by = (cy - rad * 1.05).round() as i32;
                    let bx = bx.clamp(4, (w_dip as i32 - bw - 4).max(4));
                    let by = by.clamp(4, (h_dip as i32 - bh - 4).max(4));
                    c.fill_rect(bx, by, bw, bh, reward_card_bg);
                    c.stroke_rect(bx, by, bw, bh, 1, bright_gold);
                    c.draw_text_centered(&step.order.to_string(), bx, by, bw, bh, 10.5, bright_gold);
                }
            }
            return;
        }
        if let Some(ref picker) = scene.socket_picker {
            use dbt::core::midway::pregame::{
                socket_picker_cell_badge_rect, socket_picker_hold_badge_rect, OverlayDipRect,
                SocketHintTag, SocketPickerKind,
            };
            let rl = (picker.rect.x * w_dip).round() as i32;
            let rt = (picker.rect.y * h_dip).round() as i32;
            let rw = (picker.rect.w * w_dip).round().max(16.0) as i32;
            let rh = (picker.rect.h * h_dip).round().max(14.0) as i32;
            let r_dip = OverlayDipRect::new(
                picker.rect.x * w_dip,
                picker.rect.y * h_dip,
                (picker.rect.x + picker.rect.w) * w_dip,
                (picker.rect.y + picker.rect.h) * h_dip,
            );
            let mut picker_lbl = dbt::core::i18n::format_socket_hint(Language::ZhCn, &picker.tag);
            let buy_green_frame = Rgba([78, 201, 118, 250]);
            let buy_green_pill = Rgba([78, 201, 118, 245]);
            let dark_ink = Rgba([17, 12, 20, 255]);
            let risk_amber_frame = Rgba([251, 146, 60, 250]);
            let unpin_amber_pill = Rgba([242, 196, 90, 245]);

            match picker.kind {
                SocketPickerKind::BestItem | SocketPickerKind::AnySocket => {
                    c.stroke_rect(rl - 1, rt - 1, rw + 2, rh + 2, 4, dark_halo);
                    c.stroke_rect(rl, rt, rw, rh, 3, buy_green_frame);
                    let desired_w =
                        (picker_lbl.chars().count() as f32 * 10.2 + 14.0).clamp(52.0, 240.0);
                    let pill = socket_picker_cell_badge_rect(r_dip, desired_w);
                    let (pl, pt, pw, ph) = (
                        pill.left.round() as i32,
                        pill.top.round() as i32,
                        pill.width().round() as i32,
                        pill.height().round() as i32,
                    );
                    c.fill_rect(pl, pt, pw, ph, buy_green_pill);
                    c.stroke_rect(pl, pt, pw, ph, 1, dark_ink);
                    c.draw_text_centered(&picker_lbl, pl, pt, pw, ph, 10.0, dark_ink);
                }
                SocketPickerKind::TransitionCarrier => {
                    c.stroke_rect(rl - 1, rt - 1, rw + 2, rh + 2, 4, dark_halo);
                    c.stroke_rect(rl, rt, rw, rh, 2, risk_amber_frame);
                    let desired_w =
                        (picker_lbl.chars().count() as f32 * 10.2 + 14.0).clamp(72.0, 240.0);
                    let pill = socket_picker_cell_badge_rect(r_dip, desired_w);
                    let (pl, pt, pw, ph) = (
                        pill.left.round() as i32,
                        pill.top.round() as i32,
                        pill.width().round() as i32,
                        pill.height().round() as i32,
                    );
                    c.fill_rect(pl, pt, pw, ph, unpin_amber_pill);
                    c.stroke_rect(pl, pt, pw, ph, 1, dark_ink);
                    c.draw_text_centered(&picker_lbl, pl, pt, pw, ph, 10.0, dark_ink);
                }
                SocketPickerKind::UpgradeSocket
                | SocketPickerKind::CleanseSocket
                | SocketPickerKind::ReplaceSocket => {
                    let frame = if picker.kind == SocketPickerKind::UpgradeSocket {
                        bright_gold
                    } else {
                        buy_green_frame
                    };
                    let pill_w =
                        ((picker_lbl.chars().count() as f32 * 10.2 + 14.0).clamp(52.0, 220.0))
                            .round() as i32;
                    let pill_h = 18i32;
                    c.stroke_rect(rl, rt, rw, rh, 2, frame);
                    let pl = (rl + (rw - pill_w) / 2).clamp(4, (w_dip as i32 - pill_w - 4).max(4));
                    let pt = (rt - pill_h - 3).max(4);
                    c.fill_rect(pl, pt, pill_w, pill_h, frame);
                    c.stroke_rect(pl, pt, pill_w, pill_h, 1, dark_ink);
                    c.draw_text_centered(&picker_lbl, pl, pt, pill_w, pill_h, 10.0, dark_ink);
                }
                SocketPickerKind::Unusable => {
                    let is_pollution_hold =
                        matches!(picker.tag, SocketHintTag::HoldAvoidPollution);
                    if matches!(
                        picker.tag,
                        SocketHintTag::HoldFor { .. } | SocketHintTag::FullHold
                    ) {
                        picker_lbl = format!(
                            "{picker_lbl} · {}",
                            dbt::core::i18n::tr(
                                Language::ZhCn,
                                dbt::core::i18n::UiKey::OverlayCloseFirstSuffix
                            )
                        );
                    }
                    let frame_col = if is_pollution_hold {
                        risk_amber_frame
                    } else {
                        bronze_muted_border
                    };
                    let text_col = if is_pollution_hold {
                        risk_amber_frame
                    } else {
                        bright_gold
                    };
                    c.stroke_rect(rl, rt, rw, rh, 2, frame_col);
                    let desired_w =
                        (picker_lbl.chars().count() as f32 * 10.2 + 18.0).clamp(84.0, 320.0);
                    let pill = socket_picker_hold_badge_rect(r_dip, desired_w, w_dip, h_dip);
                    let (pl, pt, pw, ph) = (
                        pill.left.round() as i32,
                        pill.top.round() as i32,
                        pill.width().round() as i32,
                        pill.height().round() as i32,
                    );
                    c.fill_rect(pl, pt, pw, ph, pill_bg);
                    c.stroke_rect(pl, pt, pw, ph, 1, frame_col);
                    c.draw_text_centered(&picker_lbl, pl, pt, pw, ph, 10.0, text_col);
                }
            }
            return;
        }
        if let Some(ref hint) = scene.skill_hint {
            draw_skill_hint(c, hint);
        }
        return;
    }

    // 2. Shop highlight boxes via `Place::shop_norm_to_screen` (ZERO secondary compression!)
    for b in &scene.boxes {
        let (x0, y0) = place.shop_norm_to_screen(b.rect.x as f64, b.rect.y as f64);
        let (x1, y1) =
            place.shop_norm_to_screen((b.rect.x + b.rect.w) as f64, (b.rect.y + b.rect.h) as f64);
        let rl = x0 * w_dip;
        let rt = y0 * h_dip;
        let rr = x1 * w_dip;
        let rb = y1 * h_dip;

        let bx = rl.round() as i32;
        let by = rt.round() as i32;
        let bw = (rr - rl).round().max(16.0) as i32;
        let bh = (rb - rt).round().max(14.0) as i32;

        let (frame_col, fill_col, dashed, stroke_w) = match b.kind {
            HighlightKind::PrimaryBuy => (
                Rgba([62, 224, 134, 250]),
                Rgba([62, 224, 134, 24]),
                false,
                3,
            ),
            HighlightKind::SuggestPin => (
                Rgba([186, 152, 255, 242]),
                Rgba([186, 152, 255, 20]),
                false,
                2,
            ),
            HighlightKind::SuggestUnpin => (
                Rgba([244, 174, 72, 245]),
                Rgba([244, 174, 72, 22]),
                false,
                2,
            ),
            HighlightKind::ExtraPin => (
                Rgba([255, 184, 48, 245]),
                Rgba([255, 184, 48, 24]),
                false,
                2,
            ),
            HighlightKind::OverpricedPartWarn => (
                Rgba([251, 146, 60, 250]),
                Rgba([251, 146, 60, 30]),
                false,
                2,
            ),
        };

        c.fill_rect(bx, by, bw, bh, fill_col);
        if dashed {
            c.stroke_dashed_rect(bx, by, bw, bh, stroke_w, 6, 4, frame_col);
        } else {
            c.stroke_rect(bx, by, bw, bh, stroke_w, frame_col);
        }

        // Top tag pill aligned above top edge of box (V2b single corner tag, zero sub_label)
        let tag_lbl = dbt::core::i18n::format_overlay_tag(Language::ZhCn, &b.tag);
        let pill_w = (tag_lbl.chars().count() as f32 * 10.5 + 16.0).clamp(52.0, 200.0);
        let pill_h = 19.0f32;
        let px = rl.round() as i32;
        let py = (rt - pill_h - 2.0).max(4.0).round() as i32;
        let pw = pill_w.round() as i32;
        let ph = pill_h.round() as i32;
        let (bg, txt_col) = match b.kind {
            HighlightKind::PrimaryBuy => (Rgba([62, 224, 134, 250]), Rgba([10, 24, 16, 255])),
            HighlightKind::SuggestPin => (Rgba([186, 152, 255, 242]), Rgba([20, 14, 34, 255])),
            HighlightKind::SuggestUnpin => (Rgba([244, 174, 72, 242]), Rgba([28, 16, 4, 255])),
            HighlightKind::ExtraPin => (Rgba([255, 184, 48, 245]), Rgba([24, 16, 4, 255])),
            HighlightKind::OverpricedPartWarn => (Rgba([234, 88, 12, 248]), Rgba([250, 250, 252, 255])),
        };
        c.fill_rect(px, py, pw, ph, bg);
        c.stroke_rect(px, py, pw, ph, 1, frame_col);
        c.draw_text_centered(&tag_lbl, px, py, pw, ph, 11.0, txt_col);
    }

    // 3. Reroll bronze halo
    if scene.show_reroll_hint {
        if let Some(rr_norm) = scene.reroll_rect {
            let (x0, y0) = place.shop_norm_to_screen(rr_norm.x as f64, rr_norm.y as f64);
            let (x1, y1) = place.shop_norm_to_screen(
                (rr_norm.x + rr_norm.w) as f64,
                (rr_norm.y + rr_norm.h) as f64,
            );
            let ox = (x0 * w_dip - 3.0).round() as i32;
            let oy = (y0 * h_dip - 3.0).round() as i32;
            let ow = ((x1 - x0) * w_dip + 6.0).round() as i32;
            let oh = ((y1 - y0) * h_dip + 6.0).round() as i32;
            c.fill_rect(ox, oy, ow, oh, reroll_wash);
            c.stroke_rect(ox, oy, ow, oh, 2, reroll_halo);
            let formatted_reroll =
                dbt::core::i18n::format_reroll_tag(Language::ZhCn, scene.reroll_tag);
            let lbl = if formatted_reroll.is_empty() {
                "刷新商店"
            } else {
                formatted_reroll.as_str()
            };
            let bx = ox + ow + 8;
            let by = oy + 4;
            let bw = 96;
            let bh = (oh - 8).max(20);
            c.fill_rect(bx, by, bw, bh, pill_bg);
            c.stroke_rect(bx, by, bw, bh, 1, reroll_halo);
            c.draw_text_centered(lbl, bx, by, bw, bh, 11.0, gold_frame);
        }
    }

    // 4. 0-Star empty-state bright-gold banner centered above main shop columns (mirrors `midway_overlay.rs`)
    if scene.no_starred_targets {
        let (x0, y0) = place.shop_norm_to_screen(0.25, 0.118);
        let (x1, _) = place.shop_norm_to_screen(0.75, 0.118);
        let pill_w = 330;
        let pill_h = 30;
        let cx = ((x0 + x1) * 0.5 * w_dip).round() as i32;
        let lx = (cx - pill_w / 2).clamp(8, (w_dip as i32 - pill_w - 8).max(8));
        let ty = (y0 * h_dip).max(8.0).round() as i32;
        c.fill_rect(lx, ty, pill_w, pill_h, reward_card_bg);
        c.stroke_rect(lx, ty, pill_w, pill_h, 2, bright_gold);
        c.draw_text_centered(
            "☆ 先在侧栏点星收藏目标装",
            lx,
            ty,
            pill_w,
            pill_h,
            11.5,
            bright_gold,
        );
    }

    // 4b. Clean empty-shop save-gold pill (`攒钱合 <目标名>`)
    if let Some(ref item_id) = scene.save_for_item_id {
        let (x0, y0) = place.shop_norm_to_screen(0.40, 0.774);
        let (x1, _) = place.shop_norm_to_screen(0.60, 0.774);
        let lbl = dbt::core::i18n::format_save_gold_note(Language::ZhCn, item_id);
        let pill_w = 186;
        let pill_h = 22;
        let cx = ((x0 + x1) * 0.5 * w_dip).round() as i32;
        let lx = (cx - pill_w / 2).clamp(8, (w_dip as i32 - pill_w - 8).max(8));
        let ty = (y0 * h_dip).max(8.0).round() as i32;
        c.fill_rect(lx, ty, pill_w, pill_h, pill_bg);
        c.stroke_rect(lx, ty, pill_w, pill_h, 1, pin_dash_frame);
        c.draw_text_centered(&lbl, lx, ty, pill_w, pill_h, 10.2, text_muted);
    }
}

/// Render the 3-panel v0.2.6 real 4K overlay verification sheet + 3 standalone full-DIP images.
pub fn cmd_render_v026_3x4k(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::data::Archetype;
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom::game::{Game as MomGame, Skill as MomSkill};
    use dbt::core::midway::mom_engine::{build_mom_overlay_scene, MomVisionEngine};
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::recommend::build_recommendation_board;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v026/verify-3x4k.png"));
    let out_dir = out_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("target/verify/v026"));
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let db_bytes = std::fs::read(repo_root.join("assets").join("midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&db_bytes)?;

    let shop_png = fixture_path("v026_shop_4k.png");
    let rubick_png = fixture_path("v026_rubick_4k.png");
    let crumpy_png = fixture_path("v026_crumpy_4k.png");

    let render_single = |src_rgba: &RgbaImage,
                         scene: &dbt::core::midway::shop::OverlayScene,
                         save_name: &str|
     -> Result<RgbaImage, String> {
        // 3840x2160 @ 200% Windows DPI => 1920x1080 exact 1:1 DIP canvas
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = src_rgba.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        let resized_bg = DynamicImage::ImageRgba8(src_rgba.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        c.img = resized_bg;
        render_midway_overlay_exact(&mut c, scene, src_rgba.width(), src_rgba.height(), scale);
        let single_path = out_dir.join(save_name);
        c.img
            .save(&single_path)
            .map_err(|e| format!("save {}: {e}", single_path.display()))?;
        println!("Saved standalone 4K overlay: {}", single_path.display());
        Ok(c.img)
    };

    // ---- 1. Shop 4K (Kunkka Lv6, 1,197g, gsi_gold_authoritative=true, with skill_hint) ----
    let shop_rgba = image::open(&shop_png)
        .map_err(|e| format!("open shop 4k: {e}"))?
        .to_rgba8();
    let shop_shot =
        Shot::from_rgba_scaled(shop_rgba.width(), shop_rgba.height(), shop_rgba.as_raw(), 0);
    let shop_bag = vec![
        "item_phase_boots".to_string(),
        "item_void_stone".to_string(),
        "item_ring_of_health".to_string(),
        "item_bracer".to_string(),
        "item_magic_wand".to_string(),
    ];
    let shop_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 4,
        bag: shop_bag.clone(),
        gold: 1197,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let shop_analysis = engine.analyze_shot(&shop_shot, &shop_ctx, 1.0)?;
    let shop_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &shop_bag,
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    // Construct realistic Kunkka Lv6 GSI snapshot (including innate + sub-ability to verify 4-skill filter!)
    let kunkka_lv6_game = MomGame {
        event: true,
        id: "v026_verify".into(),
        state: "game_in_progress".into(),
        hero: "npc_dota_hero_kunkka".into(),
        level: 6,
        gold: 1197,
        alive: true,
        ability_points: Some(0),
        skills: vec![
            MomSkill { name: "kunkka_torrent".into(), level: 1, ult: false, passive: false, active: true },
            MomSkill { name: "kunkka_tidebringer".into(), level: 3, ult: false, passive: false, active: true },
            MomSkill { name: "kunkka_x_marks_the_spot".into(), level: 1, ult: false, passive: false, active: true },
            MomSkill { name: "kunkka_return".into(), level: 1, ult: false, passive: false, active: true },
            MomSkill { name: "kunkka_admirals_rum".into(), level: 1, ult: false, passive: true, active: true },
            MomSkill { name: "kunkka_ghostship".into(), level: 1, ult: true, passive: false, active: true },
        ],
        ..MomGame::default()
    };
    let shop_skill_hint =
        engine.recommend_skill_up(&kunkka_lv6_game, &shop_analysis.souvenirs);
    let shop_scene = build_mom_overlay_scene(
        &shop_analysis,
        &db,
        &shop_board,
        &shop_bag,
        1197,
        true,
        0,
        shop_skill_hint.clone(),
    );
    let img1 = render_single(&shop_rgba, &shop_scene, "1-shop-4k.png")?;

    // ---- 2. Rubick Visitor 4K (Kunkka Lv3, 893g) ----
    let rubick_rgba = image::open(&rubick_png)
        .map_err(|e| format!("open rubick 4k: {e}"))?
        .to_rgba8();
    let rubick_shot =
        Shot::from_rgba_scaled(rubick_rgba.width(), rubick_rgba.height(), rubick_rgba.as_raw(), 0);
    let rubick_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 2,
        bag: vec![],
        gold: 893,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let rubick_analysis = engine.analyze_shot(&rubick_shot, &rubick_ctx, 1.0)?;
    let rubick_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let rubick_scene = build_mom_overlay_scene(
        &rubick_analysis,
        &db,
        &rubick_board,
        &[],
        893,
        true,
        0,
        None,
    );
    let img2 = render_single(&rubick_rgba, &rubick_scene, "2-rubick-4k.png")?;

    // ---- 3. Crumpy 4K (Kunkka Lv7, 1,827g, recognizes bottom-right souvenir & gives card 3 +1.50%) ----
    let crumpy_rgba = image::open(&crumpy_png)
        .map_err(|e| format!("open crumpy 4k: {e}"))?
        .to_rgba8();
    let crumpy_shot =
        Shot::from_rgba_scaled(crumpy_rgba.width(), crumpy_rgba.height(), crumpy_rgba.as_raw(), 0);
    let crumpy_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 5,
        bag: vec![],
        gold: 1827,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let crumpy_analysis = engine.analyze_shot(&crumpy_shot, &crumpy_ctx, 1.0)?;
    let crumpy_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let crumpy_scene = build_mom_overlay_scene(
        &crumpy_analysis,
        &db,
        &crumpy_board,
        &[],
        1827,
        true,
        0,
        None,
    );
    let img3 = render_single(&crumpy_rgba, &crumpy_scene, "3-crumpy-4k.png")?;

    // ---- Stitch crisp 3-panel vertical sheet (width = 1640 <= 1800px, each panel 1600x900) ----
    let pad = 20i32;
    let pw = 1600u32;
    let ph = 900u32;
    let header_h = 42i32;
    let bar_h = 26i32;
    let gap = 16i32;
    let sheet_w = pw + (pad as u32) * 2;
    let sheet_h = (header_h + 3 * (bar_h + ph as i32) + 2 * gap + pad) as u32;
    let mut sheet = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    sheet.draw_text_clipped(
        "Fulcrum v0.2.6 Real 4K Overlay Verification (3x 4K · Exact Place::shop_norm_to_screen · Sub-label Inside Box · Skill-Up Pill · Independent Skip Banner)",
        pad,
        12,
        pw as i32,
        15.0,
        C_BRONZE,
    );

    let s1 = format!(
        "[1/3] 商店 4K (昆卡 Lv6 · 1,197g 权威GSI) | boxes={} unread={} offers={} skill_hint={:?}",
        shop_scene.boxes.len(),
        shop_analysis.shop.unread,
        shop_analysis.shop.offers.len(),
        shop_skill_hint
            .as_ref()
            .map(|h| h.ability_zh.clone())
    );
    let s2 = format!(
        "[2/3] 拉比克访客 4K (昆卡 Lv3 · 893g) | npc={} pick={:?} skip={} cards={}",
        rubick_analysis
            .reward
            .as_ref()
            .map(|r| r.npc_en.as_str())
            .unwrap_or("none"),
        rubick_analysis
            .reward
            .as_ref()
            .and_then(|r| r.pick_idx.and_then(|i| r.cards.get(i)))
            .map(|c| format!("{} ({:+.1}%)", c.name_zh, c.win_delta)),
        rubick_analysis.reward.as_ref().is_some_and(|r| r.skip),
        rubick_analysis.reward.as_ref().map(|r| r.cards.len()).unwrap_or(0),
    );
    let s3 = format!(
        "[3/3] 炸毛怪 4K (昆卡 Lv7 · 1,827g) | souvs={:?} pick={:?} skip={}",
        crumpy_analysis.souvenirs,
        crumpy_analysis
            .reward
            .as_ref()
            .and_then(|r| r.pick_idx.and_then(|i| r.cards.get(i)))
            .map(|c| format!("{} ({:+.2}%)", c.name_zh, c.win_delta)),
        crumpy_analysis.reward.as_ref().is_some_and(|r| r.skip),
    );

    let panels = [(&s1, &img1), (&s2, &img2), (&s3, &img3)];
    let mut y = header_h;
    for (title, img) in panels {
        sheet.fill_rect(pad, y, pw as i32, bar_h, C_SLATE_1);
        sheet.stroke_rect(pad, y, pw as i32, bar_h, 1, C_BRONZE_DIM);
        sheet.draw_text_clipped(title, pad + 10, y + 6, pw as i32 - 20, 12.0, C_WIN_POS);
        y += bar_h;
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(pw, ph, FilterType::Lanczos3)
            .to_rgba8();
        for py_i in 0..ph {
            for px_i in 0..pw {
                sheet.img.put_pixel(
                    pad as u32 + px_i,
                    y as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        sheet.stroke_rect(pad, y, pw as i32, ph as i32, 1, C_BRONZE_DIM);
        y += ph as i32 + gap;
    }

    sheet
        .img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.2.6 3x4K verification sheet: {} ({}x{})",
        out_path.display(),
        sheet_w,
        sheet_h
    );
    Ok(())
}

/// Render the 5-panel v0.2.7 verification grid (`target/verify/v027/verify-v027-grid.png`):
/// - Panel 1: Idle state (0 neutral capsules, 0 fake gold, natural single-list)
/// - Panel 2: R0 Keen Beacon -> one-time auto-switch (unbiased R0 WR)
/// - Panel 3: R3 multi-capsule wrap (4 capsules across 2 clean rows, zero overflow) + positive-WR `可转` hint bar
/// - Panel 4: Real 4K shop overlay (exact runtime `build_mom_overlay_scene_full`: core/part/augment, bottom `craft_at` at `x=0.475, y=0.855` never covering hero portrait, right-bottom `+1` heart `必买命` at `y=0.752`)
/// - Panel 5: R14 final shop (`末关清仓`, 0 SuggestPin, Shard + Life-buy + aggressive reroll)
pub fn cmd_render_v027_grid(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom::read::Offer;
    use dbt::core::midway::mom_engine::{build_mom_overlay_scene_full, MomVisionEngine};
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::MidwaySession;
    use std::collections::BTreeMap;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v027/verify-v027-grid.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("create {}: {e}", parent.display()))?;
    }

    let db_bytes = std::fs::read(repo_root.join("assets").join("midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&db_bytes)?;

    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let shop_png = fixture_path("v026_shop_4k.png");
    let shop_rgba = image::open(&shop_png)
        .map_err(|e| format!("open shop 4k: {e}"))?
        .to_rgba8();
    let shop_shot =
        Shot::from_rgba_scaled(shop_rgba.width(), shop_rgba.height(), shop_rgba.as_raw(), 0);
    let shop_bag = vec![
        "item_phase_boots".to_string(),
        "item_void_stone".to_string(),
        "item_ring_of_health".to_string(),
        "item_bracer".to_string(),
        "item_magic_wand".to_string(),
    ];
    let shop_ctx = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 4,
        bag: shop_bag.clone(),
        gold: 1197,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let base_analysis = engine.analyze_shot(&shop_shot, &shop_ctx, 1.0)?;

    // Helper: draw compact Window 2 panel mirroring `midway_ui.rs` (including 2-row capsule wrap!)
    let render_panel_card = |c: &mut Canvas,
                             px: i32,
                             py: i32,
                             pw: i32,
                             ph: i32,
                             title: &str,
                             sess: &MidwaySession| {
        c.fill_rect(px, py, pw, ph, C_BG_OBSIDIAN);
        c.stroke_rect(px, py, pw, ph, 1, C_BRONZE_DIM);
        c.fill_rect(px + 1, py + 1, pw - 2, 28, C_SLATE_1);
        c.draw_text_clipped(title, px + 10, py + 7, pw - 20, 12.5, C_BRONZE);

        // Hero strip
        let hy = py + 36;
        c.fill_rect(px + 12, hy, 200, 28, C_SLATE_1);
        c.stroke_rect(px + 12, hy, 200, 28, 1, C_BRONZE_DARK);
        let hzh = db
            .hero(&sess.hero_npc)
            .map(|h| h.zh.as_str())
            .unwrap_or(&sess.hero_npc);
        c.draw_text_clipped(&format!("{hzh}  ▾"), px + 20, hy + 6, 184, 13.0, C_IVORY);
        if sess.live_match_active {
            c.draw_text_clipped(
                &format!("{} 金", sess.gold),
                px + 228,
                hy + 6,
                120,
                13.0,
                C_BRONZE,
            );
        }

        // Archetype capsules with 2-row wrap (max 3 per row, zero overflow!)
        let ay0 = hy + 36;
        c.draw_text_clipped("流派", px + 12, ay0 + 4, 30, 11.0, C_ASH);
        let caps = &sess.visible_archetypes;
        let max_per_row = 3usize;
        let row_h = 22i32;
        let row_gap = 4i32;
        let mut strip_bottom = ay0 + row_h;
        for (row_idx, chunk_start) in (0..caps.len()).step_by(max_per_row).take(2).enumerate() {
            let chunk_end = if row_idx == 1 {
                caps.len()
            } else {
                (chunk_start + max_per_row).min(caps.len())
            };
            let row_slice = &caps[chunk_start..chunk_end];
            let ry = ay0 + (row_idx as i32) * (row_h + row_gap);
            strip_bottom = ry + row_h;
            let row_w = ((row_slice.len().max(1) as i32) * 144).clamp(124, pw - 58);
            let seg_w = row_w / row_slice.len().max(1) as i32;
            for (i, cap) in row_slice.iter().enumerate() {
                let sx = px + 44 + (i as i32) * seg_w;
                let active = cap.id == sess.selected_archetype_id;
                c.fill_rect(sx, ry, seg_w - 2, row_h, if active { C_BRONZE_WELL } else { C_SLATE_2 });
                c.stroke_rect(sx, ry, seg_w - 2, row_h, 1, if active { C_BRONZE } else { C_BRONZE_DARK });
                let lbl = format!("{} {}", cap.name_zh, format_share_int(cap.clear_share));
                c.draw_text_centered(
                    &lbl,
                    sx,
                    ry,
                    seg_w - 2,
                    row_h,
                    10.5,
                    if active { C_BRONZE } else { C_IVORY },
                );
            }
        }

        let mut cy = strip_bottom + 8;
        if let Some(ref hint) = sess.switch_hint {
            c.fill_rect(px + 12, cy, pw - 24, 22, C_BRONZE_WELL);
            c.stroke_rect(px + 12, cy, pw - 24, 22, 1, C_BRONZE);
            c.draw_text_clipped(
                &format!("可转 {} ({})", hint.name_zh, format_share_int(hint.clear_share)),
                px + 20,
                cy + 4,
                pw - 64,
                11.0,
                C_BRONZE,
            );
            c.draw_text_centered("×", px + pw - 34, cy, 22, 22, 11.5, C_ASH);
            cy += 28;
        }

        // Top 6 natural items in 2 columns
        let col_w = (pw - 32) / 2;
        for (idx, item) in sess.board.core.iter().take(6).enumerate() {
            let col = (idx % 2) as i32;
            let row = (idx / 2) as i32;
            let ix = px + 12 + col * (col_w + 8);
            let iy = cy + row * 48;
            if iy + 42 > py + ph - 8 {
                break;
            }
            let is_ant = item.category == dbt::core::midway::data::ItemCategory::Antique;
            c.fill_rect(ix, iy, col_w, 42, if is_ant { C_ANTIQUE_WELL } else { C_SLATE_1 });
            c.stroke_rect(ix, iy, col_w, 42, 1, if is_ant { C_ANTIQUE } else { C_BRONZE_DARK });
            c.draw_text_clipped(&item.zh, ix + 8, iy + 5, col_w - 64, 11.5, C_IVORY);
            c.draw_text_clipped(
                &format_clear_share(item.clear_share, item.clear_count),
                ix + col_w - 52,
                iy + 5,
                46,
                11.0,
                C_WIN_POS,
            );
            c.draw_text_clipped(
                &format!("{}g", item.cost),
                ix + 8,
                iy + 24,
                80,
                10.0,
                C_ASH,
            );
        }
    };

    // Build 3 session states (real MidwaySession state machine)
    let mut s1 = MidwaySession::new(&db, BTreeMap::new(), false);
    s1.select_hero(&db, "npc_dota_hero_kunkka");

    let mut s2 = MidwaySession::new(&db, BTreeMap::new(), false);
    s2.select_hero(&db, "npc_dota_hero_kunkka");
    s2.live_match_active = true;
    s2.gold = 650;
    s2.round = 1;
    s2.toggle_souvenir(&db, "deploy_turrets");

    // Panel 3: R3 with 4 capsules (2 hero + 2 neutral) wrapping cleanly across 2 rows
    //          + strictly positive-WR switch_hint (`法系鬼船 58.4%` -> `可转 基恩炮台 61.4%`)
    let mut s3 = MidwaySession::new(&db, BTreeMap::new(), false);
    s3.select_hero(&db, "npc_dota_hero_kunkka");
    s3.live_match_active = true;
    s3.gold = 2480;
    s3.round = 3;
    s3.toggle_souvenir(&db, "deploy_turrets");
    s3.toggle_souvenir(&db, "death_ward");

    // Panel 4: Real 4K shop overlay (with real bottom craft_at aligned to "可从物品栏合成" at x=0.475, y=0.855,
    // right-column standalone augment, and 0-life right-bottom `+1` heart buy-life box at y=0.752)
    let mut a4 = base_analysis.clone();
    a4.lives = Some(0);
    a4.shop.life = Some(1000);
    a4.shop.life_max = false;
    // Inject a craftable target recipe price matching Kunkka's board (aligned to "可从物品栏合成" card at shop-norm x=0.455, y=0.785)
    if let Some(first_target) = s1.board.core.first().and_then(|r| db.item(&r.item_id)) {
        if first_target.recipe_cost > 0 {
            a4.shop.craft = vec![first_target.recipe_cost];
            a4.shop.craft_at = vec![(0.455, 0.785)];
        }
    }
    let scene4 = build_mom_overlay_scene_full(
        &a4,
        &db,
        &s1.board,
        &shop_bag,
        5500,
        true,
        0,
        None,
        6,
        6,
        &[],
        Some(0),
    );

    // Panel 5: R14 final shop (`末关清仓`, 0 SuggestPin, right-column Shard + buy-life + aggressive reroll)
    let mut a5 = base_analysis.clone();
    a5.round = Some((14, false));
    a5.lives = Some(1);
    a5.shop.life = Some(800);
    a5.shop.life_max = false;
    a5.shop.reroll = Some((100, 0));
    a5.shop.offers.push(Offer {
        id: "item_aghanims_shard".into(),
        price: 1400,
        was: 0,
        x: 0.742,
        y: 0.365,
        sure: true,
        ..Default::default()
    });
    let scene5 = build_mom_overlay_scene_full(
        &a5,
        &db,
        &s1.board,
        &shop_bag,
        2200,
        true,
        0,
        None,
        14,
        6,
        &[],
        Some(1),
    );

    let render_shop_panel = |scene: &dbt::core::midway::shop::OverlayScene| -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = shop_rgba.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(shop_rgba.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, shop_rgba.width(), shop_rgba.height(), scale);
        Ok(c.img)
    };
    let img4 = render_shop_panel(&scene4)?;
    let img5 = render_shop_panel(&scene5)?;

    // Assemble 1680 x 960 crisp 2-row verification grid (<= 1800px wide)
    let gw = 1680u32;
    let gh = 960u32;
    let mut grid = Canvas::new(gw, gh, C_BG_OUTER)?;
    grid.draw_text_clipped(
        "Fulcrum v0.2.7 返修终验拼图 · 31英雄流派清洗 / 双闸状态机 / 多胶囊折行 / 4K真实坐标对齐",
        20,
        12,
        1640,
        15.0,
        C_BRONZE,
    );

    // Top row: 3 Window-2 cards (each 536 x 370)
    render_panel_card(&mut grid, 20, 44, 536, 370, "1. 待机态 · 0中立胶囊 · 0假金币 · 自然单榜", &s1);
    render_panel_card(&mut grid, 572, 44, 536, 370, "2. R0 拿到基恩炮台 · 开局单次自动切 (R0无偏胜率)", &s2);
    render_panel_card(&mut grid, 1124, 44, 536, 370, "3. R3 多胶囊折行 (4胶囊零溢出) · 正向胜率可转提示", &s3);

    // Bottom row: 2 16:9 4K shop overlay panels (each 812 x 457)
    let sw = 812u32;
    let sh = 457u32;
    let bot_y = 432i32;
    for (idx, (title, img)) in [
        ("4. 商店叠加层 · 核心/配件/强化/底栏可合成(对准可从物品栏合成)/+1红心必买命", &img4),
        ("5. 末关 (R14 盛大终场) · 末关清仓 · 0锁定 · 右列魔晶 · 买命 · 清仓刷新", &img5),
    ]
    .into_iter()
    .enumerate()
    {
        let bx = 20 + (idx as i32) * (sw as i32 + 16);
        grid.fill_rect(bx, bot_y, sw as i32, 26, C_SLATE_1);
        grid.stroke_rect(bx, bot_y, sw as i32, 26, 1, C_BRONZE_DIM);
        grid.draw_text_clipped(title, bx + 10, bot_y + 6, sw as i32 - 20, 11.5, C_WIN_POS);
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(sw, sh, FilterType::Lanczos3)
            .to_rgba8();
        for py_i in 0..sh {
            for px_i in 0..sw {
                grid.img.put_pixel(
                    bx as u32 + px_i,
                    (bot_y + 26) as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        grid.stroke_rect(bx, bot_y + 26, sw as i32, sh as i32, 1, C_BRONZE_DIM);
    }

    grid.img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.2.7 verification grid: {} ({}x{})",
        out_path.display(),
        gw,
        gh
    );
    Ok(())
}

/// Faithful v0.2.8 Window 2 `460×600` panel renderer mirroring `src/platform/midway_ui.rs`:
/// - Multi-row wrapping `<流派短名> <XX.X%>` archetype capsules
/// - Optional 0-star empty-state guidance strip (`☆ 点星标收藏目标装，进店自动追踪`)
/// - Optional `可转` switch-hint bar & `末关清仓` pill
/// - Dual columns: `核心装` (left, win-rate delta) | `功能装` (right, Plan 1 `出场 XX%`)
/// - Expanded inline craft tree drawer (`22×16` icons)
#[allow(clippy::too_many_arguments)]
fn draw_v028_window2_panel(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    db: &MidwayDb,
    hero_db: &HeroDb,
    item_atlas: &PortraitAtlas<'_>,
    hero_atlas: &PortraitAtlas<'_>,
    sess: &MidwaySession,
) {
    use dbt::core::midway::recommend::ItemBucket;

    let pw = 460;
    let ph = 600;
    let pad = 12;

    c.fill_rect(ox, oy, pw, ph, C_BG_OBSIDIAN);
    let (st_lbl, st_col, st_bg, st_bdr) = if sess.live_match_active {
        ("迷乱对局中", C_WIN_POS, Rgba([18, 34, 24, 255]), C_WIN_POS)
    } else {
        ("迷乱待机", C_IRON, C_SLATE_2, C_BRONZE_DARK)
    };
    draw_unified_top_bar(
        c,
        ox,
        oy,
        brand_icon,
        AppMode::Midway,
        st_lbl,
        st_col,
        st_bg,
        st_bdr,
    );

    // Hero strip (`y = 42..72`)
    let sel_x = ox + pad;
    let sel_y = oy + 42;
    c.fill_rect(sel_x, sel_y, 214, 30, C_SLATE_1);
    c.stroke_rect(sel_x, sel_y, 214, 30, 1, C_BRONZE_DARK);
    let hzh = db
        .hero(&sess.hero_npc)
        .map(|h| h.zh.as_str())
        .unwrap_or(&sess.hero_npc);
    draw_hero_portrait_or_monogram(
        c,
        hero_db,
        hero_atlas,
        &sess.hero_npc,
        hzh,
        sel_x + 4,
        sel_y + 2,
        48,
        27,
    );
    c.draw_text_clipped(hzh, sel_x + 58, sel_y + 8, 128, 13.0, C_IVORY);
    c.draw_text_centered("▾", sel_x + 192, sel_y, 18, 30, 12.0, C_ASH);

    if sess.round >= 14 && sess.live_match_active {
        let fx = ox + 236;
        c.fill_rect(fx, sel_y + 5, 68, 20, C_BRONZE_WELL);
        c.stroke_rect(fx, sel_y + 5, 68, 20, 1, C_BRONZE);
        c.draw_text_centered("末关清仓", fx, sel_y + 5, 68, 20, 10.0, C_BRONZE);
    }
    if sess.live_match_active {
        c.draw_text_right(
            &format!("{} 金", sess.gold),
            ox + 444,
            sel_y + 8,
            12.0,
            C_BRONZE,
        );
    }

    // Archetype capsules (`y = 78..`, up to 2 rows, max 3 per row)
    let ay0 = oy + 78;
    c.draw_text_clipped("流派", ox + pad, ay0 + 5, 28, 9.8, C_ASH);
    let caps = &sess.visible_archetypes;
    let max_per_row = 3usize;
    let row_h = 22i32;
    let row_gap = 4i32;
    let mut strip_bottom = ay0 + row_h;
    for (row_idx, chunk_start) in (0..caps.len()).step_by(max_per_row).take(2).enumerate() {
        let chunk_end = if row_idx == 1 {
            caps.len()
        } else {
            (chunk_start + max_per_row).min(caps.len())
        };
        let row_slice = &caps[chunk_start..chunk_end];
        let ry = ay0 + (row_idx as i32) * (row_h + row_gap);
        strip_bottom = ry + row_h;
        let avail_w = pw - 56;
        let row_w = ((row_slice.len().max(1) as i32) * 136).clamp(124, avail_w);
        let seg_w = row_w / row_slice.len().max(1) as i32;
        for (i, cap) in row_slice.iter().enumerate() {
            let sx = ox + 42 + (i as i32) * seg_w;
            let active = cap.id == sess.selected_archetype_id;
            c.fill_rect(
                sx,
                ry,
                seg_w - 3,
                row_h,
                if active { C_BRONZE_WELL } else { C_SLATE_2 },
            );
            c.stroke_rect(
                sx,
                ry,
                seg_w - 3,
                row_h,
                1,
                if active { C_BRONZE } else { C_BRONZE_DARK },
            );
            let lbl = format!("{} {}", cap.name_zh, format_share_int(cap.clear_share));
            c.draw_text_centered(
                &lbl,
                sx,
                ry,
                seg_w - 3,
                row_h,
                9.8,
                if active { C_BRONZE } else { C_IVORY },
            );
        }
    }

    let vp_bot = oy + 574;
    let mut cy = strip_bottom + 8;

    // Switch-hint bar if present
    if let Some(ref hint) = sess.switch_hint {
        c.fill_rect(ox + pad, cy, 432, 20, C_BRONZE_WELL);
        c.stroke_rect(ox + pad, cy, 432, 20, 1, C_BRONZE);
        c.draw_text_clipped(
            &format!("可转 {} ({})", hint.name_zh, format_share_int(hint.clear_share)),
            ox + pad + 8,
            cy + 4,
            390,
            10.0,
            C_BRONZE,
        );
        c.draw_text_centered("×", ox + pad + 410, cy, 20, 20, 11.0, C_ASH);
        cy += 24;
    }

    // Active Archetype Playstyle Guide (`#13161C` + left `2px` `#B89758` bar + `#D8D2C5` 11.5px wrapped text)
    let guide_zh = sess.active_guide_zh(db).trim();
    if !guide_zh.is_empty() {
        let g_lines = ((guide_zh.chars().count() as f32 * 11.5) / 412.0).ceil().clamp(1.0, 3.0) as i32;
        let box_h = (g_lines * 15 + 12).max(38);
        c.fill_rect(ox + pad, cy, 432, box_h, Rgba([19, 22, 28, 255]));
        c.fill_rect(ox + pad, cy + 2, 2, (box_h - 4).max(4), Rgba([184, 151, 88, 255]));
        c.draw_wrapped_text(
            guide_zh,
            ox + pad + 10,
            cy + 6,
            414,
            11.2,
            15,
            3,
            Rgba([216, 210, 197, 255]),
        );
        cy += box_h + 6;
    }

    // 0-Star empty-state light guidance strip (vanishes immediately on >= 1 star)
    let starred_core_cnt = sess.board.core.iter().filter(|r| r.starred).count();
    let starred_util_cnt = sess.board.utility.iter().filter(|r| r.starred).count();
    if starred_core_cnt + starred_util_cnt == 0 {
        c.fill_rect(ox + pad, cy, 432, 20, C_BRONZE_WELL);
        c.stroke_rect(ox + pad, cy, 432, 20, 1, C_BRONZE_DIM);
        c.draw_text_clipped(
            "点 ☆ 收藏要追踪的目标装",
            ox + pad + 8,
            cy + 4,
            416,
            10.0,
            C_BRONZE,
        );
        cy += 24;
    }

    // Dual Column Headers
    let core_title = if starred_core_cnt > 0 {
        format!("核心装 · 锁{starred_core_cnt}")
    } else {
        "核心装".to_string()
    };
    let util_title = if starred_util_cnt > 0 {
        format!("功能装 · 锁{starred_util_cnt}")
    } else {
        "功能装".to_string()
    };
    c.draw_text_clipped(&core_title, ox + 12, cy, 212, 10.5, C_BRONZE);
    c.draw_text_clipped(&util_title, ox + 232, cy, 212, 10.5, C_TEAL);
    cy += 18;

    let draw_v028_card = |c: &mut Canvas, x: i32, y: i32, rec: &RecommendedItem| {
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

        if let Some(im) = decode_atlas_image(item_atlas, rec.icon_id) {
            c.blit_rgba(&im, x + 5, y + 8, 36, 26);
        } else {
            c.fill_rect(x + 5, y + 8, 36, 26, C_SLATE_2);
        }
        c.stroke_rect(
            x + 5,
            y + 8,
            36,
            26,
            1,
            if is_ant { C_ANTIQUE } else { C_BRONZE_DIM },
        );

        let nm = truncate_chars(&rec.zh, if is_ant { 6 } else { 8 });
        c.draw_text_clipped(&nm, x + 46, y + 5, if is_ant { 118 } else { 138 }, 11.0, C_IVORY);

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

        // Line 2 Left: Core = win-rate delta; Utility = Plan 1 `出场 XX%`
        if rec.bucket == ItemBucket::Utility {
            let pick_pct = (rec.pick_rate * 100.0).round().max(1.0) as i32;
            c.draw_text_clipped(
                &format!("出场 {pick_pct}%"),
                x + 46,
                y + 23,
                68,
                10.0,
                Rgba([130, 198, 190, 240]),
            );
        } else {
            let wp_lbl = format_clear_share(rec.clear_share, rec.clear_count);
            let wp_col = match rec.clear_share {
                Some(pct) if rec.clear_count > 0 && pct >= 20.0 => C_IVORY,
                Some(_) if rec.clear_count > 0 => C_ASH,
                _ => C_IRON,
            };
            c.draw_text_clipped(&wp_lbl, x + 46, y + 23, 46, 10.0, wp_col);
        }

        let (price_lbl, price_col) = if !sess.live_match_active {
            (format!("{}g", rec.cost), C_ASH)
        } else if rec.craft.completed {
            ("已有".to_string(), C_BRONZE)
        } else if rec.craft.remaining_gold_needed <= sess.gold {
            ("可合".to_string(), C_WIN_POS)
        } else {
            (
                format!("差 {}g", rec.craft.remaining_gold_needed - sess.gold),
                C_ASH,
            )
        };
        c.draw_text_right(&price_lbl, x + w - 6, y + 23, 9.8, price_col);
    };

    let rows = sess.board.core.len().max(sess.board.utility.len());
    for i in 0..rows {
        if cy + 42 > vp_bot {
            break;
        }
        let left = sess.board.core.get(i);
        let right = sess.board.utility.get(i);
        if let Some(rec) = left {
            draw_v028_card(c, ox + 12, cy, rec);
        }
        if let Some(rec) = right {
            draw_v028_card(c, ox + 232, cy, rec);
        }
        cy += 46;

        for rec in [left, right].into_iter().flatten() {
            if sess.expanded_items.contains(&rec.item_id) && cy + 60 < vp_bot {
                cy = draw_drawer(c, ox + 12, cy, 432, rec, item_atlas);
            }
        }
    }

    if cy + 26 <= vp_bot {
        cy += 4;
        c.fill_rect(ox + 12, cy, 432, 24, C_SLATE_1);
        c.stroke_rect(ox + 12, cy, 432, 24, 1, C_BRONZE_DIM);
        c.draw_text_clipped(
            &format!("▸ 其他 ({})", sess.board.other.len()),
            ox + 20,
            cy + 6,
            400,
            10.0,
            C_BRONZE,
        );
    }

    // Slim scrollbar & footer
    c.fill_rect(ox + 452, oy + 114, 4, 120, C_BRONZE_DIM);
    c.fill_rect(ox + 8, oy + 576, pw - 16, 1, C_BRONZE_DARK);
    let foot = if sess.live_match_active {
        format!("第 {} 关 · 实时追踪", sess.round)
    } else {
        "等待商店".to_string()
    };
    c.draw_text_clipped(&foot, ox + 12, oy + 581, 240, 9.8, C_IRON);
    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DARK);
}

/// Render BOTH v0.2.8 verification sheets (`<= 1800px` wide) under `target/verify/v028/`:
/// 1) `verify-v028-ui-grid.png` (4-panel Window 2 dual-column UI verification)
/// 2) `verify-v028-shop-overlay.png` (3-panel real 4K narrow + 0-star + wide 5-col shop overlay verification)
pub fn cmd_render_v028_grid(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::{build_mom_overlay_scene_full, MomVisionEngine};
    use dbt::core::midway::mom_place::Shot;

    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v028"));
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let assets = repo_root.join("assets");
    let db = MidwayDb::from_json(
        &std::fs::read(assets.join("midway_data.json"))
            .map_err(|e| format!("read midway_data.json: {e}"))?,
    )?;
    let hero_db = HeroDb::from_json(
        &std::fs::read(assets.join("meta_matrix.json"))
            .map_err(|e| format!("read meta_matrix.json: {e}"))?,
    )?;
    let items_bin = std::fs::read(assets.join("midway_items.bin"))
        .map_err(|e| format!("read midway_items.bin: {e}"))?;
    let heroes_bin = std::fs::read(assets.join("hero_portraits.bin"))
        .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
    let item_atlas = PortraitAtlas::parse(&items_bin)?;
    let hero_atlas = PortraitAtlas::parse(&heroes_bin)?;
    let brand_icon = image::open(assets.join("icon.png"))
        .map_err(|e| format!("open icon.png: {e}"))?
        .to_rgba8();

    // ==================== SHEET 1: verify-v028-ui-grid.png (980 x 1300) ====================
    // Panel 1: Hoodwink idle 0-star empty guidance (3 natural archetypes)
    let mut s1 = MidwaySession::new(&db, BTreeMap::new(), false);
    s1.select_hero(&db, "npc_dota_hero_hoodwink");

    // Panel 2: Hoodwink switched to 2nd archetype + starred core & util (empty-state pill gone, live gold)
    let mut s2 = MidwaySession::new(&db, BTreeMap::new(), false);
    s2.select_hero(&db, "npc_dota_hero_hoodwink");
    s2.live_match_active = true;
    s2.gold = 1850;
    s2.round = 5;
    if let Some(second_arch) = s2.visible_archetypes.get(1).map(|c| c.id.clone()) {
        s2.select_archetype_id(&db, &second_arch);
    }
    let s2_stars: Vec<String> = s2
        .board
        .core
        .iter()
        .take(2)
        .chain(s2.board.utility.iter().take(1))
        .map(|r| r.item_id.clone())
        .collect();
    for id in s2_stars {
        s2.toggle_star(&db, &id);
    }

    // Panel 3: Legion Commander multi-archetype with expanded craft tree drawer
    let mut s3 = MidwaySession::new(&db, BTreeMap::new(), false);
    s3.select_hero(&db, "npc_dota_hero_legion_commander");
    s3.live_match_active = true;
    s3.gold = 1420;
    s3.round = 4;
    if let Some(first_core) = s3.board.core.first().map(|r| r.item_id.clone()) {
        s3.toggle_star(&db, &first_core);
        s3.expanded_items.insert(first_core);
    }

    // Panel 4: Kunkka live match with neutral capsule (deploy_turrets) + R14 final-shop liquidation
    let mut s4 = MidwaySession::new(&db, BTreeMap::new(), false);
    s4.select_hero(&db, "npc_dota_hero_kunkka");
    s4.live_match_active = true;
    s4.gold = 3450;
    s4.round = 14;
    s4.toggle_souvenir(&db, "deploy_turrets");
    if let Some(first_core) = s4.board.core.first().map(|r| r.item_id.clone()) {
        s4.toggle_star(&db, &first_core);
    }

    let ui_w = 980u32;
    let ui_h = 1300u32;
    let mut ui_grid = Canvas::new(ui_w, ui_h, C_BG_OUTER)?;
    ui_grid.draw_text_clipped(
        "Fulcrum v0.2.8 Window 2 UI 验收拼图 · 左列胜率增益 / 右列方案1出场率 / 0收藏轻提示 / 31英雄零空列",
        20,
        12,
        940,
        14.0,
        C_BRONZE,
    );

    let ui_panels = [
        (20, 42, "1. 森海飞霞 · 3自然流派 + 0收藏空态轻提示 (待机0假金币)", &s1),
        (500, 42, "2. 森海飞霞 · 切副流派 + 收藏核心/功能装 (提示消失·实时差价)", &s2),
        (20, 672, "3. 军团指挥官 · 多流派 + 展开核心装合成树抽屉", &s3),
        (500, 672, "4. 昆卡 · 中立胶囊 (基恩炮台) + R14 末关清仓态", &s4),
    ];
    for (px, py, title, sess) in ui_panels {
        ui_grid.draw_text_clipped(title, px, py, 460, 11.2, C_ASH);
        draw_v028_window2_panel(
            &mut ui_grid,
            px,
            py + 18,
            &brand_icon,
            &db,
            &hero_db,
            &item_atlas,
            &hero_atlas,
            sess,
        );
    }
    let ui_out = out_dir.join("verify-v028-ui-grid.png");
    ui_grid
        .img
        .save(&ui_out)
        .map_err(|e| format!("save {}: {e}", ui_out.display()))?;
    println!(
        "Rendered v0.2.8 UI grid: {} ({}x{})",
        ui_out.display(),
        ui_w,
        ui_h
    );

    // ==================== SHEET 2: verify-v028-shop-overlay.png (1640 x 2830) ====================
    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let shop_4k_a = fixture_path("v026_shop_4k.png");
    let shop_4k_b = fixture_path("shop_4k.png");
    let shop_4k_c = fixture_path("v028_shop_wide5_4k.png");

    let rgba_a = image::open(&shop_4k_a)
        .map_err(|e| format!("open shop A: {e}"))?
        .to_rgba8();
    let shot_a = Shot::from_rgba_scaled(rgba_a.width(), rgba_a.height(), rgba_a.as_raw(), 0);
    let bag_a = vec![
        "item_phase_boots".to_string(),
        "item_void_stone".to_string(),
        "item_ring_of_health".to_string(),
        "item_bracer".to_string(),
        "item_magic_wand".to_string(),
    ];
    let ctx_a = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 4,
        bag: bag_a.clone(),
        gold: 1197,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let mut analysis_a = engine.analyze_shot(&shot_a, &ctx_a, 1.0)?;
    // Set lives = 1 so the right-bottom narrow-shop `买命` box renders directly on the real 800g `+1` heart card!
    analysis_a.lives = Some(1);
    let mut stars_a = HashSet::new();
    stars_a.insert("item_echo_sabre".to_string());
    stars_a.insert("item_pers".to_string());
    let board_a = dbt::core::midway::recommend::build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        dbt::core::midway::data::Archetype::Physical,
        &bag_a,
        &stars_a,
        &HashSet::new(),
        &HashMap::new(),
    );
    let scene_a = build_mom_overlay_scene_full(
        &analysis_a,
        &db,
        &board_a,
        &bag_a,
        1197,
        true,
        0,
        None,
        4,
        6,
        &[],
        Some(1),
    );

    // Panel B: Real 4K Shop B (947g, 2 lives, 0 stars -> empty-star top pill, ZERO unstarred boxes, ZERO buy-life!)
    let rgba_b = image::open(&shop_4k_b)
        .map_err(|e| format!("open shop B: {e}"))?
        .to_rgba8();
    let shot_b = Shot::from_rgba_scaled(rgba_b.width(), rgba_b.height(), rgba_b.as_raw(), 0);
    let ctx_b = Ctx {
        hero: "npc_dota_hero_kunkka".to_string(),
        diff: 6,
        round: 2,
        bag: vec![],
        gold: 947,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let mut analysis_b = engine.analyze_shot(&shot_b, &ctx_b, 1.0)?;
    analysis_b.lives = Some(2);
    let board_b_empty = dbt::core::midway::recommend::build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        dbt::core::midway::data::Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let scene_b = build_mom_overlay_scene_full(
        &analysis_b,
        &db,
        &board_b_empty,
        &[],
        947,
        true,
        0,
        None,
        2,
        6,
        &[],
        Some(2),
    );

    // Panel C: Real 4K 5-column (4+1) wide shop screenshot (Owner 19:34 Legion Commander, 2275g, 2 lives non-final,
    // bag holds Perseverance, starred Ristul's Devotion + Spell Prism + Daedalus).
    // Verifies: 5-column alignment + intermediate column headers (Vladmir's & Quickening Charm) direct buy
    // without Blades of Attack cross-attributing to Daedalus + 2-life non-final zero buy-life prompt.
    let rgba_c = image::open(&shop_4k_c)
        .map_err(|e| format!("open shop C (real 5-col 4K): {e}"))?
        .to_rgba8();
    let shot_c = Shot::from_rgba_scaled(rgba_c.width(), rgba_c.height(), rgba_c.as_raw(), 0);
    let bag_c = vec!["item_pers".to_string()];
    let ctx_c = Ctx {
        hero: "npc_dota_hero_legion_commander".to_string(),
        diff: 6,
        round: 6,
        bag: bag_c.clone(),
        gold: 2275,
        factor: 1.0,
        cap: 9,
        ..Ctx::default()
    };
    let mut analysis_c = engine.analyze_shot(&shot_c, &ctx_c, 1.0)?;
    analysis_c.lives = Some(2);
    let mut stars_c = HashSet::new();
    stars_c.insert("item_ristuls_devotion".to_string());
    stars_c.insert("item_dc_spell_prism".to_string());
    stars_c.insert("item_greater_crit".to_string());
    let board_c = dbt::core::midway::recommend::build_recommendation_board(
        &db,
        "npc_dota_hero_legion_commander",
        dbt::core::midway::data::Archetype::Physical,
        &bag_c,
        &stars_c,
        &HashSet::new(),
        &HashMap::new(),
    );
    let scene_c = build_mom_overlay_scene_full(
        &analysis_c,
        &db,
        &board_c,
        &bag_c,
        2275,
        true,
        0,
        None,
        6,
        6,
        &[],
        Some(2),
    );
    println!(
        "Panel C (real 5-col 4K): cols={:?}, offers={:?}, life={:?}, boxes={:?}",
        analysis_c
            .shop
            .cols
            .iter()
            .map(|c| (&c.id, c.total, c.x))
            .collect::<Vec<_>>(),
        analysis_c
            .shop
            .offers
            .iter()
            .map(|o| (&o.id, o.lto, o.price, o.x, o.y))
            .collect::<Vec<_>>(),
        analysis_c.shop.life,
        scene_c
            .boxes
            .iter()
            .map(|b| (format!("{:?}", b.kind), &b.tag))
            .collect::<Vec<_>>(),
    );

    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    let ov_a = render_overlay_1080(&rgba_a, &scene_a)?;
    let ov_b = render_overlay_1080(&rgba_b, &scene_b)?;
    let ov_c = render_overlay_1080(&rgba_c, &scene_c)?;

    let pad = 20i32;
    let pw = 1600u32;
    let ph = 900u32;
    let header_h = 42i32;
    let bar_h = 26i32;
    let gap = 16i32;
    let ov_sheet_w = pw + (pad as u32) * 2;
    let ov_sheet_h = (header_h + 3 * (bar_h + ph as i32) + 2 * gap + pad) as u32;
    let mut ov_sheet = Canvas::new(ov_sheet_w, ov_sheet_h, C_BG_OUTER)?;
    ov_sheet.draw_text_clipped(
        "Fulcrum v0.2.8 商店叠加层实景对齐验收 · 原版1:1坐标 / 窄店(3+1) vs 真实4K宽店(4+1) / 半成品列顶直购 / 2命不催买命",
        pad,
        12,
        pw as i32,
        14.5,
        C_BRONZE,
    );

    let t_a = format!(
        "[1/3] 真实4K窄店(3+1列) · 1命800g买命严丝合缝(cx=0.737,cy=0.738) + 收藏回音战刃列顶锁/散件 + 底栏可合675g | boxes={}",
        scene_a.boxes.len()
    );
    let t_b = format!(
        "[2/3] 真实4K窄店(3+1列) · 0收藏顶部小胶囊 + 2命非末关绝不催买命 + 零未收藏装备框 + 右列强化精准对齐 | boxes={}",
        scene_b.boxes.len()
    );
    let t_c = format!(
        "[3/3] 真实4K实拍(军团2275g·2命·持坚韧球) · 祭品&加速护符半成品列顶直购(零攻击之爪串台) + 2命不催买命 | boxes={}",
        scene_c.boxes.len()
    );

    let mut y = header_h;
    for (title, img) in [(&t_a, &ov_a), (&t_b, &ov_b), (&t_c, &ov_c)] {
        ov_sheet.fill_rect(pad, y, pw as i32, bar_h, C_SLATE_1);
        ov_sheet.stroke_rect(pad, y, pw as i32, bar_h, 1, C_BRONZE_DIM);
        ov_sheet.draw_text_clipped(title, pad + 10, y + 6, pw as i32 - 20, 11.8, C_WIN_POS);
        y += bar_h;
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(pw, ph, FilterType::Lanczos3)
            .to_rgba8();
        for py_i in 0..ph {
            for px_i in 0..pw {
                ov_sheet.img.put_pixel(
                    pad as u32 + px_i,
                    y as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        ov_sheet.stroke_rect(pad, y, pw as i32, ph as i32, 1, C_BRONZE_DIM);
        y += ph as i32 + gap;
    }

    let ov_out = out_dir.join("verify-v028-shop-overlay.png");
    ov_sheet
        .img
        .save(&ov_out)
        .map_err(|e| format!("save {}: {e}", ov_out.display()))?;
    println!(
        "Rendered v0.2.8 Shop Overlay verification: {} ({}x{})",
        ov_out.display(),
        ov_sheet_w,
        ov_sheet_h
    );

    // Print complete 31-hero archetype & dual-column summary table for coordinator audit
    println!("\n=== 31-HERO v0.2.8 DUAL-COLUMN SUMMARY ===");
    let mut empty_col_heroes = 0usize;
    for hero in &db.raw.heroes {
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, &hero.npc);
        let mut parts = Vec::new();
        let mut hero_has_empty = false;
        let archs: Vec<(String, String, f32)> = sess
            .visible_archetypes
            .iter()
            .map(|c| (c.id.clone(), c.name_zh.clone(), c.clear_share))
            .collect();
        for (aid, aname, awr) in &archs {
            sess.select_archetype_id(&db, aid);
            let cn = sess.board.core.len();
            let un = sess.board.utility.len();
            if cn == 0 || un == 0 {
                hero_has_empty = true;
            }
            let top_c: Vec<&str> = sess.board.core.iter().take(2).map(|r| r.zh.as_str()).collect();
            let top_u: Vec<&str> = sess.board.utility.iter().take(2).map(|r| r.zh.as_str()).collect();
            parts.push(format!(
                "{aname}({awr:.1}%): L={cn}[{}] R={un}[{}]",
                top_c.join("/"),
                top_u.join("/")
            ));
        }
        if hero_has_empty {
            empty_col_heroes += 1;
        }
        println!("{} ({}) | {}", hero.zh, hero.short, parts.join(" ; "));
    }
    println!("EMPTY_COL_HEROES: {empty_col_heroes}/{}", db.raw.heroes.len());
    Ok(())
}

/// Render the v0.2.9 Mode 2 `280 DIP` collapsed combat strip (or standard `184×32` strip when `guide_zh` is empty),
/// matching `src/platform/ui_chrome.rs` & `CollapsedStripLayout::midway_with_guide` pixel-for-pixel.
#[allow(clippy::too_many_arguments)]
fn draw_v029_collapsed_strip(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    hero_zh: &str,
    arch_zh: &str,
    guide_zh: &str,
    click_through: bool,
    show_ct_bounds: bool,
) -> (i32, i32) {
    use dbt::core::ui_nav::CollapsedStripLayout;

    let strip = if guide_zh.trim().is_empty() {
        CollapsedStripLayout::standard()
    } else {
        CollapsedStripLayout::midway_with_guide(guide_zh)
    };
    let w = strip.width.round() as i32;
    let h = strip.height.round() as i32;
    let top_h = 32i32;

    c.fill_rect(ox, oy, w, h, C_BG_OBSIDIAN);
    c.stroke_rect(ox, oy, w, h, 1, C_BRONZE);
    c.blit_rgba(brand_icon, ox + 8, oy + 8, 16, 16);

    if strip.guide_rect.is_none() {
        c.draw_text_clipped("DBT", ox + 28, oy + 10, 66, 10.5, C_IVORY);
    } else {
        let title = truncate_chars(&format!("{hero_zh} · {arch_zh}"), 14);
        c.draw_text_clipped(&title, ox + 28, oy + 10, 162, 10.5, C_IVORY);
        c.fill_rect(ox + 6, oy + top_h, w - 12, 1, C_BRONZE_DARK);
    }

    let ct = strip.btn_click_through;
    let ex = strip.btn_expand;
    let (ct_bg, ct_bdr, ct_fg) = if click_through {
        (C_BRONZE_WELL, C_BRONZE, C_BRONZE)
    } else {
        (C_SLATE_2, C_BRONZE_DARK, C_IVORY)
    };
    let (ct_x, ct_y, ct_w, ct_h) = (
        ox + ct.left.round() as i32,
        oy + ct.top.round() as i32,
        ct.width().round() as i32,
        ct.height().round() as i32,
    );
    c.fill_rect(ct_x, ct_y, ct_w, ct_h, ct_bg);
    c.stroke_rect(ct_x, ct_y, ct_w, ct_h, 1, ct_bdr);
    c.draw_text_centered("穿透", ct_x, ct_y, ct_w, ct_h, 9.2, ct_fg);

    let (ex_x, ex_y, ex_w, ex_h) = (
        ox + ex.left.round() as i32,
        oy + ex.top.round() as i32,
        ex.width().round() as i32,
        ex.height().round() as i32,
    );
    c.fill_rect(ex_x, ex_y, ex_w, ex_h, C_SLATE_2);
    c.stroke_rect(ex_x, ex_y, ex_w, ex_h, 1, C_BRONZE_DARK);
    c.draw_text_centered("展开", ex_x, ex_y, ex_w, ex_h, 9.2, C_IVORY);

    if show_ct_bounds {
        let fb = strip.ct_floating_bounds();
        c.stroke_dashed_rect(
            ox + fb.left.round() as i32 - 2,
            oy + fb.top.round() as i32 - 2,
            fb.width().round() as i32 + 4,
            fb.height().round() as i32 + 4,
            1,
            4,
            3,
            C_WIN_POS,
        );
    }

    if let Some(gr) = strip.guide_rect {
        let gx = ox + gr.left.round() as i32;
        let gy = oy + gr.top.round() as i32;
        let gw = gr.width().round() as i32;
        let gh = gr.height().round() as i32;
        c.fill_rect(gx, gy, gw, gh, Rgba([19, 22, 28, 240]));
        c.fill_rect(gx, gy + 2, 2, (gh - 4).max(4), Rgba([184, 151, 88, 255]));
        c.draw_wrapped_text(
            guide_zh.trim(),
            gx + 8,
            gy + 4,
            gw - 12,
            11.0,
            15,
            5,
            Rgba([216, 210, 197, 255]),
        );
    }

    (w, h)
}

/// Render all 3 v0.2.9 final verification sheets (`<= 1800px` wide) under `target/verify/v029/`:
/// 1) `verify-v029-ui-guides.png` — Expanded archetype guide_zh + Collapsed 280 DIP combat strips (short/long + ct_floating_bounds)
/// 2) `verify-v029-pregame-overlays.png` — Real 4K Hero Pick Grid direct overlay + Real 8×8 Perk Tree gold ring overlay
/// 3) `verify-v029-hud-skill-and-shop.png` — 2×2 grid: HUD skill-up (1pt vs 0pt) + Timbersaw Owned-Part 4K + Timbersaw 7g Eul's 4K
pub fn cmd_render_v029_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::data::Archetype;
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::{MomVisionEngine, SkillUpHint};
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::recommend::build_recommendation_board;
    use std::collections::{HashMap, HashSet};

    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v029"));
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let assets = repo_root.join("assets");
    let db = MidwayDb::from_json(
        &std::fs::read(assets.join("midway_data.json"))
            .map_err(|e| format!("read midway_data.json: {e}"))?,
    )?;
    let hero_db = HeroDb::from_json(
        &std::fs::read(assets.join("meta_matrix.json"))
            .map_err(|e| format!("read meta_matrix.json: {e}"))?,
    )?;
    let items_bin = std::fs::read(assets.join("midway_items.bin"))
        .map_err(|e| format!("read midway_items.bin: {e}"))?;
    let heroes_bin = std::fs::read(assets.join("hero_portraits.bin"))
        .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
    let item_atlas = PortraitAtlas::parse(&items_bin)?;
    let hero_atlas = PortraitAtlas::parse(&heroes_bin)?;
    let brand_icon = image::open(assets.join("icon.png"))
        .map_err(|e| format!("open icon.png: {e}"))?
        .to_rgba8();

    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    // ==================== SHEET 1: verify-v029-ui-guides.png (1340 × 672) ====================
    let mut s_timber = MidwaySession::new(&db, BTreeMap::new(), false);
    s_timber.select_hero(&db, "npc_dota_hero_shredder");
    s_timber.live_match_active = true;
    s_timber.gold = 2485;
    s_timber.round = 6;
    if let Some(first_core) = s_timber.board.core.first().map(|r| r.item_id.clone()) {
        s_timber.toggle_star(&db, &first_core);
    }

    let mut s_kunkka = MidwaySession::new(&db, BTreeMap::new(), false);
    s_kunkka.select_hero(&db, "npc_dota_hero_kunkka");
    s_kunkka.live_match_active = true;
    s_kunkka.gold = 1850;
    s_kunkka.round = 4;
    if let Some(second_arch) = s_kunkka.visible_archetypes.get(1).map(|c| c.id.clone()) {
        s_kunkka.select_archetype_id(&db, &second_arch);
    }
    if let Some(first_core) = s_kunkka.board.core.first().map(|r| r.item_id.clone()) {
        s_kunkka.toggle_star(&db, &first_core);
    }

    // Find a short (~40 chars) and long (~64 chars) guide_zh from actual 79 baked guides
    let (mut short_hero, mut short_arch, mut short_guide) =
        ("伐木机".to_string(), "法系锯盘".to_string(), s_timber.active_guide_zh(&db).to_string());
    let (mut long_hero, mut long_arch, mut long_guide) =
        ("昆卡".to_string(), "物理水刀".to_string(), s_kunkka.active_guide_zh(&db).to_string());
    let mut min_len = usize::MAX;
    let mut max_len = 0usize;
    for h in &db.raw.heroes {
        for a in &h.build_archetypes {
            let n = a.guide_zh.chars().count();
            if n < min_len {
                min_len = n;
                short_hero = h.zh.clone();
                short_arch = a.name_zh.clone();
                short_guide = a.guide_zh.clone();
            }
            if n > max_len {
                max_len = n;
                long_hero = h.zh.clone();
                long_arch = a.name_zh.clone();
                long_guide = a.guide_zh.clone();
            }
        }
    }

    let ui_w = 1340u32;
    let ui_h = 672u32;
    let mut ui_sheet = Canvas::new(ui_w, ui_h, C_BG_OUTER)?;
    ui_sheet.draw_text_clipped(
        "Fulcrum v0.2.9 流派玩法讲解验收 · 展开态 dark-iron 讲解条 + 折叠态 280 DIP 实战条（短/长文案 & [穿透]/[展开] 浮点区对齐）",
        20,
        12,
        1300,
        13.5,
        C_BRONZE,
    );

    ui_sheet.draw_text_clipped(
        "1. 展开态 · 伐木机流派讲解（紧贴流派胶囊下、双列标题上）",
        20,
        38,
        460,
        11.2,
        C_WIN_POS,
    );
    draw_v028_window2_panel(
        &mut ui_sheet,
        20,
        56,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &s_timber,
    );

    ui_sheet.draw_text_clipped(
        "2. 展开态 · 切英雄/切流派瞬时联动更新讲解文案",
        500,
        38,
        460,
        11.2,
        C_WIN_POS,
    );
    draw_v028_window2_panel(
        &mut ui_sheet,
        500,
        56,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &s_kunkka,
    );

    // Right column: 3 collapsed strips
    let rx = 990i32;
    let mut ry = 56i32;
    ui_sheet.draw_text_clipped(
        &format!("3a. 折叠态 280 DIP · 最短文案 ({min_len} 字)"),
        rx,
        38,
        330,
        11.0,
        C_WIN_POS,
    );
    let (_, h1) = draw_v029_collapsed_strip(
        &mut ui_sheet,
        rx,
        ry,
        &brand_icon,
        &short_hero,
        &short_arch,
        &short_guide,
        false,
        false,
    );
    ry += h1 + 26;

    ui_sheet.draw_text_clipped(
        &format!("3b. 折叠态 280 DIP · 最长文案 ({max_len} 字) + 穿透态"),
        rx,
        ry,
        330,
        11.0,
        C_WIN_POS,
    );
    ry += 18;
    let (_, h2) = draw_v029_collapsed_strip(
        &mut ui_sheet,
        rx,
        ry,
        &brand_icon,
        &long_hero,
        &long_arch,
        &long_guide,
        true,
        true,
    );
    ry += h2 + 8;
    ui_sheet.draw_text_clipped(
        "绿虚框 = ct_floating_bounds() [x=194..272, y=6..26]",
        rx,
        ry,
        330,
        9.8,
        C_WIN_POS,
    );
    ry += 28;

    ui_sheet.draw_text_clipped(
        "3c. 对照：排位 Mode 1 标准 184×32 折叠条",
        rx,
        ry,
        330,
        11.0,
        C_ASH,
    );
    ry += 18;
    let _ = draw_v029_collapsed_strip(
        &mut ui_sheet,
        rx,
        ry,
        &brand_icon,
        "",
        "",
        "",
        false,
        false,
    );

    let out1 = out_dir.join("verify-v029-ui-guides.png");
    ui_sheet
        .img
        .save(&out1)
        .map_err(|e| format!("save {}: {e}", out1.display()))?;
    println!("Rendered v0.2.9 Sheet 1: {} ({}x{})", out1.display(), ui_w, ui_h);

    // ==================== SHEET 2: verify-v029-pregame-overlays.png (1640 × 1540) ====================
    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    let pick_rgba = image::open(fixture_path("pregame-heropick-ref.png"))
        .map_err(|e| format!("open pregame-heropick-ref.png: {e}"))?
        .to_rgba8();
    let pick_shot = Shot::from_rgba_scaled(
        pick_rgba.width(),
        pick_rgba.height(),
        pick_rgba.as_raw(),
        0,
    );
    let pick_ctx = Ctx::default();
    let pick_analysis = engine.analyze_shot(&pick_shot, &pick_ctx, 1.0)?;
    let pick_board = build_recommendation_board(
        &db,
        "npc_dota_hero_kunkka",
        Archetype::Physical,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let pick_scene =
        engine.build_overlay_scene(&pick_analysis, &db, &pick_board, &[], 0, false, 0, None);
    let pick_ov = render_overlay_1080(&pick_rgba, &pick_scene)?;

    let perk_raw = image::open(fixture_path("pregame-perk-ref.png"))
        .map_err(|e| format!("open pregame-perk-ref.png: {e}"))?
        .to_rgba8();
    let perk_rgba = if perk_raw.height() > perk_raw.width() {
        let fh = (perk_raw.width() * 9 / 16).min(perk_raw.height());
        image::imageops::crop_imm(&perk_raw, 0, perk_raw.height() - fh, perk_raw.width(), fh)
            .to_image()
    } else {
        perk_raw
    };
    let perk_shot = Shot::from_rgba_scaled(
        perk_rgba.width(),
        perk_rgba.height(),
        perk_rgba.as_raw(),
        0,
    );
    let perk_analysis = engine.analyze_shot(&perk_shot, &pick_ctx, 1.0)?;
    let perk_scene =
        engine.build_overlay_scene(&perk_analysis, &db, &pick_board, &[], 0, false, 0, None);
    let perk_ov = render_overlay_1080(&perk_rgba, &perk_scene)?;

    let p2_pad = 20i32;
    let p2_w = 1600u32;
    let p2_h = 900u32;
    let p2_sheet_w = p2_w + (p2_pad as u32) * 2;
    let p2_sheet_h = (42 + 2 * (26 + p2_h as i32) + 16 + p2_pad) as u32;
    let mut pregame_sheet = Canvas::new(p2_sheet_w, p2_sheet_h, C_BG_OUTER)?;
    pregame_sheet.draw_text_clipped(
        "Fulcrum v0.2.9 局前直贴叠加层验收 · (1) 真实4K选人网格直贴（自动跳过18带锁+1已选） (2) 真实8×8升级树金环序号（剩余27点）",
        p2_pad,
        12,
        p2_w as i32,
        14.0,
        C_BRONZE,
    );

    let pick_summary = pick_scene
        .hero_pick_grid
        .as_ref()
        .map(|g| {
            format!(
                "[1/2] 真实4K选人网格直贴 · 可选{} / 带锁{} / 已选{} · Top5 零推荐锁定/已选英雄",
                g.available_count, g.locked_count, g.picked_count
            )
        })
        .unwrap_or_else(|| "[1/2] HeroPick".to_string());
    let perk_summary = perk_scene
        .perk_tree
        .as_ref()
        .map(|t| {
            format!(
                "[2/2] 真实8×8升级树直贴 · 已点亮={:?} (消耗{}点) · 剩余{}点 · 按1→{}顺序点亮",
                t.lit_per_row,
                t.spent_points,
                t.available_points,
                t.steps.len()
            )
        })
        .unwrap_or_else(|| "[2/2] PerkTree".to_string());

    let mut y2 = 42i32;
    for (title, img) in [(&pick_summary, &pick_ov), (&perk_summary, &perk_ov)] {
        pregame_sheet.fill_rect(p2_pad, y2, p2_w as i32, 26, C_SLATE_1);
        pregame_sheet.stroke_rect(p2_pad, y2, p2_w as i32, 26, 1, C_BRONZE_DIM);
        pregame_sheet.draw_text_clipped(title, p2_pad + 10, y2 + 6, p2_w as i32 - 20, 11.8, C_WIN_POS);
        y2 += 26;
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(p2_w, p2_h, FilterType::Lanczos3)
            .to_rgba8();
        for py_i in 0..p2_h {
            for px_i in 0..p2_w {
                pregame_sheet.img.put_pixel(
                    p2_pad as u32 + px_i,
                    y2 as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        pregame_sheet.stroke_rect(p2_pad, y2, p2_w as i32, p2_h as i32, 1, C_BRONZE_DIM);
        y2 += p2_h as i32 + 16;
    }

    let out2 = out_dir.join("verify-v029-pregame-overlays.png");
    pregame_sheet
        .img
        .save(&out2)
        .map_err(|e| format!("save {}: {e}", out2.display()))?;
    println!(
        "Rendered v0.2.9 Sheet 2: {} ({}x{})",
        out2.display(),
        p2_sheet_w,
        p2_sheet_h
    );

    // ==================== SHEET 3: verify-v029-hud-skill-and-shop.png (1720 × 1060) ====================
    let timber_owned_rgba = image::open(fixture_path("v029_timber_owned_4k.png"))
        .map_err(|e| format!("open timber_owned 4k: {e}"))?
        .to_rgba8();
    let timber_eul_rgba = image::open(fixture_path("v029_timber_eul_4k.png"))
        .map_err(|e| format!("open timber_eul 4k: {e}"))?
        .to_rgba8();

    // Panel (1) & (2): Bottom HUD Q/W/E/R direct skill-up on real 4K Timbersaw capture (1pt vs 0pt)
    let skill_scene_on = dbt::core::midway::shop::OverlayScene {
        shop_open: false,
        skill_hint: Some(SkillUpHint {
            ability_id: "shredder_timber_chain".to_string(),
            key_label: "W".to_string(),
            ability_zh: "伐木锯链".to_string(),
            next_level: 3,
            ready_now: true,
            slot_index: 1,
            total_slots: 4,
            is_starred_prio: false,
            data_diff_key: None,
        }),
        ..Default::default()
    };
    let skill_scene_off = dbt::core::midway::shop::OverlayScene {
        shop_open: false,
        skill_hint: None,
        ..Default::default()
    };
    let hud_on_full = render_overlay_1080(&timber_owned_rgba, &skill_scene_on)?;
    let hud_off_full = render_overlay_1080(&timber_owned_rgba, &skill_scene_off)?;
    // Crop lower-center HUD region (x=24%..76%, y=71%..100% -> 998×313) for razor-sharp Q/W/E/R inspection
    let crop_hud = |img: &RgbaImage| -> RgbaImage {
        let cx0 = (img.width() as f32 * 0.24) as u32;
        let cy0 = (img.height() as f32 * 0.68) as u32;
        let cw = (img.width() as f32 * 0.52) as u32;
        let ch = img.height() - cy0;
        image::imageops::crop_imm(img, cx0, cy0, cw, ch).to_image()
    };
    let hud_on_crop = crop_hud(&hud_on_full);
    let hud_off_crop = crop_hud(&hud_off_full);

    // Panel (3): Real 4K Timbersaw Owned-Part shop (owned Wizard Hat & Robe -> ZERO HighValueAugment/SuggestPin)
    let timber_owned_shot = Shot::from_rgba_scaled(
        timber_owned_rgba.width(),
        timber_owned_rgba.height(),
        timber_owned_rgba.as_raw(),
        0,
    );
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
    let timber_owned_res = engine.analyze_shot(&timber_owned_shot, &timber_owned_ctx, 1.0)?;
    let timber_stars: HashSet<String> = ["item_wind_waker".to_string()].into_iter().collect();
    let timber_board = build_recommendation_board(
        &db,
        "npc_dota_hero_shredder",
        Archetype::Magic,
        &timber_owned_bag,
        &timber_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let timber_owned_scene = engine.build_overlay_scene(
        &timber_owned_res,
        &db,
        &timber_board,
        &timber_owned_bag,
        4135,
        true,
        0,
        None,
    );
    let shop_owned_ov = render_overlay_1080(&timber_owned_rgba, &timber_owned_scene)?;

    // Panel (4): Real 4K Timbersaw 7g Eul's shop (Wind Waker starred -> Col 2 Eul's SuggestPin)
    let timber_eul_shot = Shot::from_rgba_scaled(
        timber_eul_rgba.width(),
        timber_eul_rgba.height(),
        timber_eul_rgba.as_raw(),
        0,
    );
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
    let timber_eul_res = engine.analyze_shot(&timber_eul_shot, &timber_eul_ctx, 1.0)?;
    let eul_board = build_recommendation_board(
        &db,
        "npc_dota_hero_shredder",
        Archetype::Magic,
        &[],
        &timber_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let timber_eul_scene = engine.build_overlay_scene(
        &timber_eul_res,
        &db,
        &eul_board,
        &[],
        7,
        true,
        0,
        None,
    );
    let shop_eul_ov = render_overlay_1080(&timber_eul_rgba, &timber_eul_scene)?;

    let s3_pad = 20i32;
    let s3_gap = 20i32;
    let cell_w = 830u32;
    let row1_h = 280u32;
    let row2_h = 467u32;
    let s3_w = (s3_pad as u32) * 2 + cell_w * 2 + s3_gap as u32; // 1720px <= 1800px
    let s3_h = (44 + 26 + row1_h as i32 + 16 + 26 + row2_h as i32 + s3_pad) as u32;
    let mut hud_sheet = Canvas::new(s3_w, s3_h, C_BG_OUTER)?;
    hud_sheet.draw_text_clipped(
        "Fulcrum v0.2.9 技能底栏直贴与商店缺陷修复四格验收 · (1) 有技能点亮框 (2) 0技能点零绘制 (3) 已拥有散件零紫框 (4) 7g风杖半成品列顶锁定",
        s3_pad,
        12,
        s3_w as i32 - s3_pad * 2,
        13.5,
        C_BRONZE,
    );

    let cells: [(i32, i32, u32, u32, &str, &RgbaImage); 4] = [
        (
            s3_pad,
            44,
            cell_w,
            row1_h,
            "(1) 真实4K底栏 Q/W/E/R 技能加点直贴框（有未用技能点 · 亮W + ↑ 加点）",
            &hud_on_crop,
        ),
        (
            s3_pad + cell_w as i32 + s3_gap,
            44,
            cell_w,
            row1_h,
            "(2) 0 技能点对照（严格零绘制，无任何残留框或下一级提示）",
            &hud_off_crop,
        ),
        (
            s3_pad,
            44 + 26 + row1_h as i32 + 16,
            cell_w,
            row2_h,
            "(3) 伐木机4K商店（已拥有巫师帽/法师长袍 · 零 HighValueAugment / 零误框）",
            &shop_owned_ov,
        ),
        (
            s3_pad + cell_w as i32 + s3_gap,
            44 + 26 + row1_h as i32 + 16,
            cell_w,
            row2_h,
            "(4) 伐木机7g收藏风之杖（第2列 EUL的神圣法杖 顶栏亮出 锁定此列 · 合→风之杖）",
            &shop_eul_ov,
        ),
    ];

    for (cx, cy, cw, ch, title, img) in cells {
        hud_sheet.fill_rect(cx, cy, cw as i32, 26, C_SLATE_1);
        hud_sheet.stroke_rect(cx, cy, cw as i32, 26, 1, C_BRONZE_DIM);
        hud_sheet.draw_text_clipped(title, cx + 8, cy + 6, cw as i32 - 16, 11.2, C_WIN_POS);
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(cw, ch, FilterType::Lanczos3)
            .to_rgba8();
        let iy = cy + 26;
        for py_i in 0..ch {
            for px_i in 0..cw {
                hud_sheet.img.put_pixel(
                    cx as u32 + px_i,
                    iy as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        hud_sheet.stroke_rect(cx, iy, cw as i32, ch as i32, 1, C_BRONZE_DIM);
    }

    let out3 = out_dir.join("verify-v029-hud-skill-and-shop.png");
    hud_sheet
        .img
        .save(&out3)
        .map_err(|e| format!("save {}: {e}", out3.display()))?;
    println!("Rendered v0.2.9 Sheet 3: {} ({}x{})", out3.display(), s3_w, s3_h);

    Ok(())
}

/// Render v0.2.10 high-resolution 4-panel verification sheet (`<= 1800px` wide) under
/// `target/verify/v0210/verify-v0210-skill-align.png`:
/// (1) Real Windranger crop with large gold `+` buttons (`1586725291223552051`): live `scan_hud_plus_buttons_in_roi` + skill & `+` dual highlight + `↑ 加点` above `+`;
/// (2) Real Windranger 4-skill 16:9 4K (`1586726196027195402`): same hero recommending distinct skills (Q vs W vs R) landing accurately on their own slots;
/// (3) Real Windranger 5-skill 4K (`1586728135129432236`) bottom `Q W E D R` alignment (Q vs R skipping Shard D) + Real Timbersaw 4K zero-regression;
/// (4) Real 4K Windranger shop bottom `可从物品栏合成` (`魔龙枪 合→弩炮 · 550g`) + Real 4K Timbersaw `锁定此列 · 合→风之杖` + 0-skill-point zero-drawing check.
pub fn cmd_render_v0210_verify(root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::data::Archetype;
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom::game::{Game as MomGame, Skill as MomSkill};
    use dbt::core::midway::mom_engine::{MomVisionEngine, SkillUpHint};
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::recommend::build_recommendation_board;
    use std::collections::{HashMap, HashSet};

    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v0210"));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let db = MidwayDb::from_json(
        &std::fs::read(root.join("assets/midway_data.json")).map_err(|e| e.to_string())?,
    )?;
    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    let wr_crop_rgba = image::open(fixture_path("v0210_wr_crop.png"))
        .map_err(|e| format!("open wr_crop: {e}"))?
        .to_rgba8();
    let wr_full_rgba = image::open(fixture_path("v0210_wr_4skill_4k.png"))
        .map_err(|e| format!("open wr_full: {e}"))?
        .to_rgba8();
    let wr_5skill_rgba = image::open(fixture_path("v0210_wr_craft_4k.png"))
        .map_err(|e| format!("open wr_5skill: {e}"))?
        .to_rgba8();
    let timber_4k_rgba = image::open(fixture_path("v029_timber_owned_4k.png"))
        .map_err(|e| format!("open timber_4k: {e}"))?
        .to_rgba8();
    let timber_eul_rgba = image::open(fixture_path("v029_timber_eul_4k.png"))
        .map_err(|e| format!("open timber_eul: {e}"))?
    .to_rgba8();

    // ==================== PANEL (1): Real Windranger gold `+` crop live detection ====================
    let wr_crop_shot = Shot::from_rgba_scaled(
        wr_crop_rgba.width(),
        wr_crop_rgba.height(),
        wr_crop_rgba.as_raw(),
        0,
    );
    let detected_btns = dbt::core::midway::pregame::scan_hud_plus_buttons_in_roi(
        &wr_crop_shot,
        0,
        0,
        wr_crop_shot.w,
        (wr_crop_shot.h as f32 * 0.52) as i32,
        70,
        170,
        35,
    );
    if detected_btns.len() != 2 {
        return Err(format!(
            "FAIL: expected exactly 2 gold '+' buttons on wr_crop, got {}: {:?}",
            detected_btns.len(),
            detected_btns
        ));
    }

    let mut p1_canvas = Canvas::new(wr_crop_rgba.width(), wr_crop_rgba.height(), C_BG_OUTER)?;
    p1_canvas.img = wr_crop_rgba.clone();
    let cw_f = wr_crop_rgba.width() as f32;
    let ch_f = wr_crop_rgba.height() as f32;
    let aspect_crop = cw_f / ch_f;
    let bright_gold = Rgba([232, 197, 116, 250]);
    let bright_gold_wash = Rgba([232, 197, 116, 36]);
    let teal_anchor = Rgba([94, 212, 198, 220]);
    let badge_bg = Rgba([16, 19, 25, 240]);

    let b0 = detected_btns[0];
    p1_canvas.stroke_dashed_rect(
        (b0.x * cw_f).round() as i32,
        (b0.y * ch_f).round() as i32,
        (b0.w * cw_f).round() as i32,
        (b0.h * ch_f).round() as i32,
        2,
        6,
        4,
        teal_anchor,
    );

    let b1 = detected_btns[1];
    let bcx = b1.x + b1.w * 0.5;
    let icon_w = b1.w * 0.883;
    let icon_h = icon_w * aspect_crop;
    let gap_y = b1.h * 0.39;
    let il = ((bcx - icon_w * 0.5) * cw_f).round() as i32;
    let it = ((b1.y + b1.h + gap_y) * ch_f).round() as i32;
    let iw = (icon_w * cw_f).round() as i32;
    let ih = (icon_h * ch_f).round() as i32;
    p1_canvas.fill_rect(il, it, iw, ih, bright_gold_wash);
    p1_canvas.stroke_rect(il - 2, it - 2, iw + 4, ih + 4, 3, bright_gold);

    let pl_b = (b1.x * cw_f).round() as i32;
    let pt_b = (b1.y * ch_f).round() as i32;
    let pw_b = (b1.w * cw_f).round() as i32;
    let ph_b = (b1.h * ch_f).round() as i32;
    p1_canvas.stroke_rect(pl_b - 2, pt_b - 2, pw_b + 4, ph_b + 4, 3, bright_gold);

    let pill_w = 78i32;
    let pill_h = 28i32;
    let pl = (pl_b + pw_b / 2 - pill_w / 2).clamp(4, wr_crop_rgba.width() as i32 - pill_w - 4);
    let pt = (pt_b - pill_h - 8).max(4);
    p1_canvas.fill_rect(pl, pt, pill_w, pill_h, badge_bg);
    p1_canvas.stroke_rect(pl, pt, pill_w, pill_h, 2, bright_gold);
    p1_canvas.draw_text_centered("↑ 加点", pl, pt, pill_w, pill_h, 15.0, bright_gold);

    // Helper for tight HUD bottom skill-bar crop
    let crop_hud_bar = |img: &RgbaImage| -> RgbaImage {
        let cx0 = (img.width() as f32 * 0.31) as u32;
        let cy0 = (img.height() as f32 * 0.77) as u32;
        let cw = (img.width() as f32 * 0.36) as u32;
        let ch = img.height() - cy0;
        image::imageops::crop_imm(img, cx0, cy0, cw, ch).to_image()
    };

    let mom_data = dbt::core::midway::mom_engine::embedded_mom_data_zh();
    let mk_wr_game = |q: i32, w: i32, e: i32, r: i32, lvl: i32, has_shard: bool| MomGame {
        event: true,
        id: "wr_verify".into(),
        state: "game_in_progress".into(),
        hero: "npc_dota_hero_windrunner".into(),
        level: lvl,
        ability_points: Some(1),
        alive: true,
        skills: vec![
            MomSkill { name: "windrunner_shackleshot_dc".into(), level: q, ult: false, passive: false, active: true },
            MomSkill { name: "windrunner_powershot_dc".into(), level: w, ult: false, passive: false, active: true },
            MomSkill { name: "windrunner_windrun_dc".into(), level: e, ult: false, passive: false, active: true },
            MomSkill { name: "windrunner_gale_force_dc".into(), level: if has_shard { 1 } else { 0 }, ult: false, passive: false, active: true },
            MomSkill { name: "windrunner_focusfire_cancel_dc".into(), level: 1, ult: false, passive: false, active: true },
            MomSkill { name: "windrunner_tailwind_dc".into(), level: 1, ult: false, passive: true, active: true },
            MomSkill { name: "windrunner_focusfire_dc".into(), level: r, ult: true, passive: false, active: true },
        ],
        ..Default::default()
    };

    // ==================== PANEL (2): Same 4-skill Windranger recommending W (top) vs R (bottom) ====================
    let wr4_w = dbt::core::midway::mom_engine::recommend_skill_up_gsi(
        mom_data,
        &mk_wr_game(1, 0, 2, 0, 4, false),
        &[],
    )
    .ok_or("wr4_w None")?;
    let wr4_r = dbt::core::midway::mom_engine::recommend_skill_up_gsi(
        mom_data,
        &mk_wr_game(0, 2, 3, 0, 6, false),
        &[],
    )
    .ok_or("wr4_r None")?;
    let wr4_w_crop = crop_hud_bar(&render_overlay_1080(
        &wr_full_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            skill_hint: Some(wr4_w),
            ..Default::default()
        },
    )?);
    let wr4_r_crop = crop_hud_bar(&render_overlay_1080(
        &wr_full_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            skill_hint: Some(wr4_r),
            ..Default::default()
        },
    )?);

    // ==================== PANEL (3): 5-skill Windranger Q vs R (skipping Shard D) + Timbersaw 4K ====================
    let wr5_q = dbt::core::midway::mom_engine::recommend_skill_up_gsi(
        mom_data,
        &mk_wr_game(0, 4, 4, 1, 10, true),
        &[],
    )
    .ok_or("wr5_q None")?;
    let wr5_r = dbt::core::midway::mom_engine::recommend_skill_up_gsi(
        mom_data,
        &mk_wr_game(0, 2, 3, 0, 6, true),
        &[],
    )
    .ok_or("wr5_r None")?;
    let wr5_q_crop = crop_hud_bar(&render_overlay_1080(
        &wr_5skill_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            skill_hint: Some(wr5_q),
            ..Default::default()
        },
    )?);
    let wr5_r_crop = crop_hud_bar(&render_overlay_1080(
        &wr_5skill_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            skill_hint: Some(wr5_r),
            ..Default::default()
        },
    )?);
    let timber_w_crop = crop_hud_bar(&render_overlay_1080(
        &timber_4k_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            skill_hint: Some(SkillUpHint {
                ability_id: "shredder_timber_chain_dc".to_string(),
                key_label: "W".to_string(),
                ability_zh: "伐木锯链".to_string(),
                next_level: 3,
                ready_now: true,
                slot_index: 1,
                total_slots: 4,
                is_starred_prio: false,
                data_diff_key: None,
            }),
            ..Default::default()
        },
    )?);

    // ==================== PANEL (4): Real 4K Craftable `魔龙枪 合→弩炮 · 550g` + Eul's `合→风之杖` + 0-pt zero draw ====================
    let wr5_shot = Shot::from_rgba_scaled(
        wr_5skill_rgba.width(),
        wr_5skill_rgba.height(),
        wr_5skill_rgba.as_raw(),
        0,
    );
    let wr5_bag = vec![
        "item_power_treads".to_string(),
        "item_lifesteal".to_string(),
        "item_blade_of_alacrity".to_string(),
        "item_reaver".to_string(),
        "item_belt_of_strength".to_string(),
    ];
    let wr5_ctx = Ctx {
        hero: "npc_dota_hero_windrunner".to_string(),
        diff: 6,
        round: 7,
        bag: wr5_bag.clone(),
        gold: 719,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let wr5_res = engine.analyze_shot(&wr5_shot, &wr5_ctx, 1.0)?;
    let wr5_stars: HashSet<String> = [
        "item_dc_ballista".to_string(),
        "item_satanic".to_string(),
        "item_sange_and_yasha".to_string(),
    ]
    .into_iter()
    .collect();
    let wr5_board = build_recommendation_board(
        &db,
        "npc_dota_hero_windrunner",
        Archetype::Physical,
        &wr5_bag,
        &wr5_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    // Pass an active `wr5_q` skill hint while shop is open to prove end-to-end that shop-open
    // completely suppresses bottom-HUD skill-up highlight (never occluding gold or `刷新商店 125`).
    let wr5_scene = engine.build_overlay_scene(
        &wr5_res,
        &db,
        &wr5_board,
        &wr5_bag,
        719,
        true,
        0,
        Some(
            dbt::core::midway::mom_engine::recommend_skill_up_gsi(
                mom_data,
                &mk_wr_game(0, 4, 4, 1, 10, true),
                &[],
            )
            .ok_or("wr5_q for shop suppression check None")?,
        ),
    );
    if wr5_scene.skill_hint.is_some() || !wr5_scene.hud_plus_buttons.is_empty() {
        return Err(format!(
            "FAIL: shop_open must suppress skill_hint & hud_plus_buttons, got hint={:?} btns={}",
            wr5_scene.skill_hint,
            wr5_scene.hud_plus_buttons.len()
        ));
    }
    let wr5_shop_ov = render_overlay_1080(&wr_5skill_rgba, &wr5_scene)?;
    let wr5_craft_crop = image::imageops::crop_imm(
        &wr5_shop_ov,
        (wr5_shop_ov.width() as f32 * 0.25) as u32,
        (wr5_shop_ov.height() as f32 * 0.67) as u32,
        (wr5_shop_ov.width() as f32 * 0.37) as u32,
        (wr5_shop_ov.height() as f32 * 0.23) as u32,
    )
    .to_image();

    let timber_eul_shot = Shot::from_rgba_scaled(
        timber_eul_rgba.width(),
        timber_eul_rgba.height(),
        timber_eul_rgba.as_raw(),
        0,
    );
    let timber_eul_res = engine.analyze_shot(
        &timber_eul_shot,
        &Ctx {
            hero: "npc_dota_hero_shredder".to_string(),
            diff: 6,
            round: 6,
            gold: 7,
            factor: 1.0,
            cap: 9,
            ..Default::default()
        },
        1.0,
    )?;
    let eul_board = build_recommendation_board(
        &db,
        "npc_dota_hero_shredder",
        Archetype::Magic,
        &[],
        &["item_wind_waker".to_string()].into_iter().collect(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let timber_eul_scene = engine.build_overlay_scene(&timber_eul_res, &db, &eul_board, &[], 7, true, 0, None);
    let timber_eul_ov = render_overlay_1080(&timber_eul_rgba, &timber_eul_scene)?;
    let timber_eul_crop = image::imageops::crop_imm(
        &timber_eul_ov,
        (timber_eul_ov.width() as f32 * 0.33) as u32,
        (timber_eul_ov.height() as f32 * 0.09) as u32,
        (timber_eul_ov.width() as f32 * 0.20) as u32,
        (timber_eul_ov.height() as f32 * 0.19) as u32,
    )
    .to_image();

    let wr_zero_crop = crop_hud_bar(&render_overlay_1080(
        &wr_full_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            skill_hint: None,
            ..Default::default()
        },
    )?);

    // ==================== Compose 2×2 High-Res Sheet (1720 × 1060) ====================
    let pad = 20i32;
    let gap = 20i32;
    let cell_w = 830u32;
    let row1_h = 400u32;
    let row2_h = 480u32;
    let sheet_w = (pad as u32) * 2 + cell_w * 2 + gap as u32; // 1720px <= 1800px
    let sheet_h = (46 + 28 + row1_h as i32 + 18 + 28 + row2_h as i32 + pad) as u32;
    let mut sheet = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    sheet.draw_text_clipped(
        "Fulcrum v0.2.10 全链路验收 · (1) 真实+按钮双检出与避让 (2) 4技能风行W/R动态切换 (3) 5技能风行Q/R跳过D + 伐木机零回归 (4) 商店开启零加点压字+魔龙枪可合成+风之杖锁定+0点零绘制",
        pad,
        14,
        sheet_w as i32 - pad * 2,
        12.4,
        C_BRONZE,
    );

    let blit_img = |sheet: &mut Canvas, cx: i32, cy: i32, cw: u32, ch: u32, img: &RgbaImage| {
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(cw, ch, FilterType::Lanczos3)
            .to_rgba8();
        for py_i in 0..ch {
            for px_i in 0..cw {
                sheet.img.put_pixel(
                    cx as u32 + px_i,
                    cy as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        sheet.stroke_rect(cx, cy, cw as i32, ch as i32, 1, C_BRONZE_DIM);
    };

    let draw_header = |sheet: &mut Canvas, cx: i32, cy: i32, cw: u32, title: &str| {
        sheet.fill_rect(cx, cy, cw as i32, 28, C_SLATE_1);
        sheet.stroke_rect(cx, cy, cw as i32, 28, 1, C_BRONZE_DIM);
        sheet.draw_text_clipped(title, cx + 8, cy + 7, cw as i32 - 16, 11.0, C_WIN_POS);
    };

    let y_r1 = 46i32;
    let y_r2 = y_r1 + 28 + row1_h as i32 + 18;
    let x_c1 = pad;
    let x_c2 = pad + cell_w as i32 + gap;

    // Cell (1): wr_crop with detected gold `+` buttons
    draw_header(
        &mut sheet,
        x_c1,
        y_r1,
        cell_w,
        "(1) 真实风行带金色+裁图：检出 2 个+按钮，W槽与+双金框贴齐，↑ 加点顶部避让",
    );
    blit_img(&mut sheet, x_c1, y_r1 + 28, cell_w, row1_h, &p1_canvas.img);

    // Cell (2): 4-skill Windranger stacked W vs R
    draw_header(
        &mut sheet,
        x_c2,
        y_r1,
        cell_w,
        "(2) 4技能风行者全屏底栏（排除天生被动与未学魔晶 · 上=推荐W强力击，下=推荐R集中火力）",
    );
    let half1 = (row1_h - 6) / 2;
    blit_img(&mut sheet, x_c2, y_r1 + 28, cell_w, half1, &wr4_w_crop);
    blit_img(&mut sheet, x_c2, y_r1 + 28 + half1 as i32 + 6, cell_w, row1_h - half1 - 6, &wr4_r_crop);

    // Cell (3): 5-skill Windranger Q (top), 5-skill Windranger R skipping D (mid), Timbersaw 4K W (bot)
    draw_header(
        &mut sheet,
        x_c1,
        y_r2,
        cell_w,
        "(3) 5技能风行 Q/W/E/D/R（上=推荐Q，中=推荐R跳过D魔晶槽）+ 伐木机4K零回归（下=推荐W）",
    );
    let third = (row2_h - 12) / 3;
    blit_img(&mut sheet, x_c1, y_r2 + 28, cell_w, third, &wr5_q_crop);
    blit_img(&mut sheet, x_c1, y_r2 + 28 + third as i32 + 6, cell_w, third, &wr5_r_crop);
    blit_img(
        &mut sheet,
        x_c1,
        y_r2 + 28 + (third as i32 + 6) * 2,
        cell_w,
        row2_h - third * 2 - 12,
        &timber_w_crop,
    );

    // Cell (4): Top-left Craftable `魔龙枪 合→弩炮 · 550g` + shop-open zero skill-up overlay over gold/`刷新商店 125`, Top-right Eul's `锁定此列 · 合→风之杖`, Bottom 0-pt zero draw
    draw_header(
        &mut sheet,
        x_c2,
        y_r2,
        cell_w,
        "(4) 商店开启零加点压字（魔龙枪合→弩炮·刷新商店125无遮挡 + 风之杖锁定）+ 0技能点零绘制（下）",
    );
    let top_h = 250u32;
    let bot_h = row2_h - top_h - 6;
    let left_w = 480u32;
    let right_w = cell_w - left_w - 6;
    blit_img(&mut sheet, x_c2, y_r2 + 28, left_w, top_h, &wr5_craft_crop);
    blit_img(&mut sheet, x_c2 + left_w as i32 + 6, y_r2 + 28, right_w, top_h, &timber_eul_crop);
    blit_img(&mut sheet, x_c2, y_r2 + 28 + top_h as i32 + 6, cell_w, bot_h, &wr_zero_crop);

    let out = out_dir.join("verify-v0210-skill-align.png");
    sheet
        .img
        .save(&out)
        .map_err(|e| format!("save {}: {e}", out.display()))?;
    println!(
        "Rendered v0.2.10 verification sheet: {} ({}x{})",
        out.display(),
        sheet_w,
        sheet_h
    );

    Ok(())
}

/// Render v0.2.11 high-resolution 4-panel verification sheet (`<= 1800px` wide) under
/// `target/verify/v0211/verify-v0211-socket-picker.png`:
/// (1) Real 4K `1586733606103941122` end-to-end OCR + `BestItem` (`slot5` 弩炮 `推荐镶嵌 · 必选充能`);
/// (2) `AnySocket` (skill/souvenir augment on same 4K modal -> Teal frame `任意空槽 · 优先成品`);
/// (3) `Unusable` (Shard augment without Shard -> zero cell frame, title-bar right `暂不建议 · 需要先买魔晶`);
/// (4) Normal non-modal 4K in-game frame -> zero socket-picker drawing (zero false positive).
pub fn cmd_render_v0211_verify(root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::data::Archetype;
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::MomVisionEngine;
    use dbt::core::midway::mom_place::{PixelRect, Place, Shot};
    use dbt::core::midway::pregame::resolve_socket_picker_overlay;
    use dbt::core::midway::recommend::build_recommendation_board;
    use std::collections::{HashMap, HashSet};

    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v0211"));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let db = MidwayDb::from_json(
        &std::fs::read(root.join("assets/midway_data.json")).map_err(|e| e.to_string())?,
    )?;
    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    let crop_modal = |img: &RgbaImage| -> RgbaImage {
        let cx0 = (img.width() as f32 * 0.455) as u32;
        let cy0 = (img.height() as f32 * 0.525) as u32;
        let cw = (img.width() as f32 * 0.525) as u32;
        let ch = (img.height() as f32 * 0.345) as u32;
        image::imageops::crop_imm(img, cx0, cy0, cw, ch).to_image()
    };

    let socket_4k_rgba = image::open(fixture_path("v0211_socket_picker_4k.png"))
        .map_err(|e| format!("open socket 4k: {e}"))?
        .to_rgba8();
    let non_modal_rgba = image::open(fixture_path("v0210_wr_4skill_4k.png"))
        .map_err(|e| format!("open non_modal 4k: {e}"))?
    .to_rgba8();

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

    // Panel (1): Real 4K end-to-end OCR -> BestItem `slot5` Ballista (`推荐镶嵌 · 必选充能`)
    let socket_shot = Shot::from_rgba_scaled(
        socket_4k_rgba.width(),
        socket_4k_rgba.height(),
        socket_4k_rgba.as_raw(),
        0,
    );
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
    let mut socket_res = engine.analyze_shot(&socket_shot, &socket_ctx, 1.0)?;
    socket_res.item_slots = socket_slots.clone();
    let p1_scene = engine.build_overlay_scene(
        &socket_res,
        &db,
        &socket_board,
        &socket_bag,
        3520,
        true,
        0,
        None,
    );
    let p1_crop = crop_modal(&render_overlay_1080(&socket_4k_rgba, &p1_scene)?);

    // Panel (2): `AnySocket` (Windranger skill augment) -> Teal frame `任意空槽 · 优先成品`
    let place = Place::of(PixelRect::new(
        0,
        0,
        socket_4k_rgba.width() as i32,
        socket_4k_rgba.height() as i32,
    ));
    let skill_affix = db
        .raw
        .affixes
        .iter()
        .find(|a| a.hero == "npc_dota_hero_windrunner" && a.pool != "Shard" && a.pool != "Scepter")
        .ok_or("no windrunner skill affix")?;
    let any_picker = resolve_socket_picker_overlay(
        &place,
        &db,
        &socket_board,
        "npc_dota_hero_windrunner",
        14,
        &socket_slots,
        &socket_bag,
        false,
        false,
        &[],
        &[],
        None,
        &skill_affix.id,
        &skill_affix.zh,
    );
    let p2_crop = crop_modal(&render_overlay_1080(
        &socket_4k_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            socket_picker: Some(any_picker),
            ..Default::default()
        },
    )?);

    // Panel (3): `Unusable` (Shard augment without Shard) -> zero cell frame, title-bar right `暂不建议 · 需要先买魔晶`
    let shard_affix = db
        .raw
        .affixes
        .iter()
        .find(|a| a.pool == "Shard")
        .ok_or("no shard affix")?;
    let unusable_picker = resolve_socket_picker_overlay(
        &place,
        &db,
        &socket_board,
        "npc_dota_hero_windrunner",
        14,
        &socket_slots,
        &socket_bag,
        false,
        false,
        &[],
        &[],
        None,
        &shard_affix.id,
        &shard_affix.zh,
    );
    let p3_crop = crop_modal(&render_overlay_1080(
        &socket_4k_rgba,
        &dbt::core::midway::shop::OverlayScene {
            shop_open: false,
            socket_picker: Some(unusable_picker),
            ..Default::default()
        },
    )?);

    // Panel (4): Real non-modal 4K frame -> end-to-end OCR confirms `socket_picker.is_none()` (zero false draw)
    let non_modal_shot = Shot::from_rgba_scaled(
        non_modal_rgba.width(),
        non_modal_rgba.height(),
        non_modal_rgba.as_raw(),
        0,
    );
    let non_modal_res = engine.analyze_shot(&non_modal_shot, &socket_ctx, 1.0)?;
    if non_modal_res.socket_picker_scan.is_some() {
        return Err(format!(
            "FAIL: non-modal 4K frame falsely triggered socket_picker_scan: {:?}",
            non_modal_res.socket_picker_scan
        ));
    }
    let p4_scene = engine.build_overlay_scene(
        &non_modal_res,
        &db,
        &socket_board,
        &socket_bag,
        3520,
        true,
        0,
        None,
    );
    let p4_crop = crop_modal(&render_overlay_1080(&non_modal_rgba, &p4_scene)?);

    // Compose 2×2 High-Res Sheet (1720 × 940, <= 1800px wide)
    let pad = 20i32;
    let gap = 20i32;
    let cell_w = 830u32;
    let cell_h = 370u32;
    let sheet_w = (pad as u32) * 2 + cell_w * 2 + gap as u32;
    let sheet_h = (46 + 28 + cell_h as i32 + 18 + 28 + cell_h as i32 + pad) as u32;
    let mut sheet = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    sheet.draw_text_clipped(
        "Fulcrum v0.2.11 强化镶嵌 3×3 弹窗验收 · (1) 真实 4K 端到端 OCR 弩炮必选充能 (2) AnySocket 优先成品 (3) Unusable 标题栏右提示 (4) 无弹窗零绘制",
        pad,
        14,
        sheet_w as i32 - pad * 2,
        12.6,
        C_BRONZE,
    );

    let blit_img = |sheet: &mut Canvas, cx: i32, cy: i32, cw: u32, ch: u32, img: &RgbaImage| {
        let scaled = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(cw, ch, FilterType::Lanczos3)
            .to_rgba8();
        for py_i in 0..ch {
            for px_i in 0..cw {
                sheet.img.put_pixel(
                    cx as u32 + px_i,
                    cy as u32 + py_i,
                    *scaled.get_pixel(px_i, py_i),
                );
            }
        }
        sheet.stroke_rect(cx, cy, cw as i32, ch as i32, 1, C_BRONZE_DIM);
    };
    let draw_header = |sheet: &mut Canvas, cx: i32, cy: i32, cw: u32, title: &str| {
        sheet.fill_rect(cx, cy, cw as i32, 28, C_SLATE_1);
        sheet.stroke_rect(cx, cy, cw as i32, 28, 1, C_BRONZE_DIM);
        sheet.draw_text_clipped(title, cx + 8, cy + 7, cw as i32 - 16, 11.0, C_WIN_POS);
    };

    let y_r1 = 46i32;
    let y_r2 = y_r1 + 28 + cell_h as i32 + 18;
    let x_c1 = pad;
    let x_c2 = pad + cell_w as i32 + gap;

    draw_header(
        &mut sheet,
        x_c1,
        y_r1,
        cell_w,
        "(1) BestItem 实拍 4K 端到端：读出「物品额外充能」→ 亮金框锁定 slot5 弩炮（推荐镶嵌 · 必选充能）",
    );
    blit_img(&mut sheet, x_c1, y_r1 + 28, cell_w, cell_h, &p1_crop);

    draw_header(
        &mut sheet,
        x_c2,
        y_r1,
        cell_w,
        "(2) AnySocket（技能/纪念品强化）：青色框锁定最值钱收藏成品格（任意空槽 · 优先成品）",
    );
    blit_img(&mut sheet, x_c2, y_r1 + 28, cell_w, cell_h, &p2_crop);

    draw_header(
        &mut sheet,
        x_c1,
        y_r2,
        cell_w,
        "(3) Unusable（未持有魔晶）：不框任何装备格，仅在标题条右侧柔和提示（暂不建议 · 需要先买魔晶）",
    );
    blit_img(&mut sheet, x_c1, y_r2 + 28, cell_w, cell_h, &p3_crop);

    draw_header(
        &mut sheet,
        x_c2,
        y_r2,
        cell_w,
        "(4) 正常对局无弹窗实拍 4K 端到端对照：socket_picker_scan = None，零误触零绘制",
    );
    blit_img(&mut sheet, x_c2, y_r2 + 28, cell_w, cell_h, &p4_crop);

    let out = out_dir.join("verify-v0211-socket-picker.png");
    sheet
        .img
        .save(&out)
        .map_err(|e| format!("save {}: {e}", out.display()))?;
    println!(
        "Rendered v0.2.11 verification sheet: {} ({}x{})",
        out.display(),
        sheet_w,
        sheet_h
    );

    // Also render real 4K Snapfire craftable-strip (`护腕 合→艾莫克之鞋 · 216g`) overlay verification image
    let wg_4k_path = fixture_path("v0211_snapfire_craft_4k.png");
    if wg_4k_path.exists() {
        let wg_rgba = image::open(wg_4k_path)
            .map_err(|e| format!("open snapfire craft 4k: {e}"))?
            .to_rgba8();
        let wg_shot = Shot::from_rgba_scaled(wg_rgba.width(), wg_rgba.height(), wg_rgba.as_raw(), 0);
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
        let wg_res = engine.analyze_shot(&wg_shot, &wg_ctx, 1.03)?;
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
        let wg_img = render_overlay_1080(&wg_rgba, &wg_scene)?;
        let wg_out = out_dir.join("verify-v0211-craft-strip.png");
        wg_img
            .save(&wg_out)
            .map_err(|e| format!("save {}: {e}", wg_out.display()))?;
        println!(
            "Rendered v0.2.11 craft-strip verification: {} ({}x{})",
            wg_out.display(),
            wg_img.width(),
            wg_img.height()
        );
    }

    Ok(())
}

/// Render v0.2.12 verification image on the owner's real 4K Oracle Lv1 Intro screenshot (`0-image.png`),
/// proving end-to-end pure-GSI (omitted `ability_points`, `PRE_GAME`) + live 5-slot `[0,1,2,4]` gold `+`
/// anchor rendering to `target/verify/v0212/verify-v0212-oracle-skill.png`.
pub fn cmd_render_v0212_verify(root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::MomVisionEngine;
    use dbt::core::midway::mom_place::{PixelRect, Place, Shot};

    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v0212"));
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| default_models_dir());
    let db = MidwayDb::from_json(
        &std::fs::read(root.join("assets/midway_data.json")).map_err(|e| e.to_string())?,
    )?;
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    let oracle_4k_path = fixture_path("v0212_oracle_skill_4k.png");
    let oracle_rgba = image::open(&oracle_4k_path)
        .map_err(|e| format!("open oracle 4k: {e}"))?
        .to_rgba8();
    let oracle_shot = Shot::from_rgba_scaled(
        oracle_rgba.width(),
        oracle_rgba.height(),
        oracle_rgba.as_raw(),
        0,
    );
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
    let oracle_res = engine.analyze_shot_with_skill_points(&oracle_shot, &oracle_ctx, 1.0, true)?;

    let hero_db = dbt::core::model::HeroDb::load_with_embedded_baseline(
        None,
        include_bytes!("../../assets/meta_matrix.json"),
    )?;
    let gsi_json = serde_json::json!({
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
    let snap = dbt::core::gsi::parse_gsi_payload(gsi_json.to_string().as_bytes(), &hero_db)?;
    let mut sess = dbt::core::midway::MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
    sess.apply_gsi(&db, &snap, 1000);
    sess.apply_mom_analysis(&db, oracle_res, 1100);

    let hint = sess
        .overlay
        .skill_hint
        .as_ref()
        .ok_or("oracle overlay.skill_hint is None")?;
    let place = Place::of(PixelRect::new(0, 0, oracle_shot.w, oracle_shot.h));
    let (icon_nr, plus_nr) = dbt::core::midway::pregame::resolve_hud_skill_rects(
        &place,
        hint.slot_index,
        hint.total_slots,
        hint.is_ultimate_slot(),
        &sess.overlay.hud_plus_buttons,
    )
    .ok_or("resolve_hud_skill_rects returned None for oracle verify")?;

    let rendered = render_overlay_1080(&oracle_rgba, &sess.overlay)?;
    let out_path = out_dir.join("verify-v0212-oracle-skill.png");
    rendered
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.2.12 Oracle skill-up verify: {} ({}x{})\n  hint: [{}] {} (slot {}/{})\n  detected '+' buttons: {}\n  icon_nr=({:.4}, {:.4}, {:.4}, {:.4}) -> 4K px ({:.0}, {:.0}, {:.0}x{:.0})\n  plus_nr=({:.4}, {:.4}, {:.4}, {:.4}) -> 4K px ({:.0}, {:.0}, {:.0}x{:.0})",
        out_path.display(),
        rendered.width(),
        rendered.height(),
        hint.key_label,
        hint.ability_zh,
        hint.slot_index,
        hint.total_slots,
        sess.overlay.hud_plus_buttons.len(),
        icon_nr.x,
        icon_nr.y,
        icon_nr.w,
        icon_nr.h,
        icon_nr.x * oracle_shot.w as f32,
        icon_nr.y * oracle_shot.h as f32,
        icon_nr.w * oracle_shot.w as f32,
        icon_nr.h * oracle_shot.h as f32,
        plus_nr.x,
        plus_nr.y,
        plus_nr.w,
        plus_nr.h,
        plus_nr.x * oracle_shot.w as f32,
        plus_nr.y * oracle_shot.h as f32,
        plus_nr.w * oracle_shot.w as f32,
        plus_nr.h * oracle_shot.h as f32,
    );
    Ok(())
}

/// Draw one 460×600 Mode 2 Window 2 Diff-5 panel (exact SPEC §3.1 layout) onto `cv` at `(ox, oy)`.
#[allow(clippy::too_many_arguments)]
fn draw_n5_window2_tile(
    cv: &mut Canvas,
    ox: i32,
    oy: i32,
    lang: dbt::core::i18n::Language,
    db: &MidwayDb,
    hero_db: &HeroDb,
    session: &MidwaySession,
    hero_atlas: &PortraitAtlas<'_>,
    item_atlas: &PortraitAtlas<'_>,
    brand_icon: Option<&RgbaImage>,
    settings_open: bool,
) {
    use dbt::core::i18n::{
        archetype_guide, archetype_name, hero_name, item_name, tr, Language, UiKey,
    };
    use dbt::core::ui_nav::SettingsPopoverLayout;

    let pw = 460i32;
    let ph = 600i32;
    let pad = 12i32;
    let content_w = 432i32;

    // 0. Forged-Iron window shell
    cv.fill_rect(ox, oy, pw, ph, C_BG_OBSIDIAN);

    // 1. Top bar (`h = 36`) using REAL `TopBarLayout::expanded_for_lang` geometry
    let tb = TopBarLayout::expanded_for_lang(AppMode::Midway, false, lang);
    cv.fill_rect(ox, oy, pw, 36, C_SLATE_1);
    cv.fill_rect(ox, oy + 35, pw, 1, C_BRONZE_DARK);
    if let Some(ic) = brand_icon {
        cv.blit_rgba(ic, ox + 10, oy + 10, 16, 16);
    }
    cv.draw_text_clipped("DBT", ox + 30, oy + 11, 68, 11.0, C_IVORY);

    let draw_chip_box = |cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, lbl: &str, active: bool| {
        cv.fill_rect(x, y, w, h, if active { C_BRONZE_WELL } else { C_SLATE_2 });
        cv.stroke_rect(x, y, w, h, 1, if active { C_BRONZE } else { C_BRONZE_DARK });
        let mut sz = if lang.is_zh() { 9.0 } else { 8.4 };
        while sz > 6.8 && cv.measure_text(lbl, sz) > (w - 4) as f32 {
            sz -= 0.4;
        }
        cv.draw_text_centered(
            lbl,
            x,
            y,
            w,
            h,
            sz,
            if active { C_BRONZE } else { Rgba([180, 184, 194, 255]) },
        );
    };

    // Mode capsule `[BP | 迷乱]`
    if let Some(amr) = tb.btn_app_mode {
        let mx = ox + amr.left.round() as i32;
        let my = oy + amr.top.round() as i32;
        let mw = amr.width().round() as i32;
        let mh = amr.height().round() as i32;
        let half = mw / 2;
        cv.fill_rect(mx, my, mw, mh, C_SLATE_2);
        cv.stroke_rect(mx, my, mw, mh, 1, C_BRONZE_DARK);
        cv.draw_text_centered(tr(lang, UiKey::ModeBp), mx, my, half, mh, 8.6, Rgba([138, 141, 150, 255]));
        cv.fill_rect(mx + half, my, mw - half, mh, C_BRONZE_WELL);
        cv.stroke_rect(mx + half, my, mw - half, mh, 1, C_BRONZE);
        let mw_lbl = tr(lang, UiKey::ModeMidway);
        let mut sz = if lang.is_zh() { 9.0 } else { 8.4 };
        while sz > 6.8 && cv.measure_text(mw_lbl, sz) > (mw - half - 4) as f32 {
            sz -= 0.4;
        }
        cv.draw_text_centered(mw_lbl, mx + half, my, mw - half, mh, sz, C_BRONZE);
    }

    // Right chips: Pass, Pin, [⚙], —, ×
    if let Some(ctr) = tb.btn_click_through {
        draw_chip_box(cv, ox + ctr.left.round() as i32, oy + ctr.top.round() as i32, ctr.width().round() as i32, ctr.height().round() as i32, tr(lang, UiKey::ClickThrough), false);
    }
    if let Some(pr) = tb.btn_pin {
        draw_chip_box(cv, ox + pr.left.round() as i32, oy + pr.top.round() as i32, pr.width().round() as i32, pr.height().round() as i32, tr(lang, UiKey::PinTop), true);
    }
    if let Some(sr) = tb.btn_settings {
        let sx = ox + sr.left.round() as i32;
        let sy = oy + sr.top.round() as i32;
        let sw = sr.width().round() as i32;
        let sh = sr.height().round() as i32;
        cv.fill_rect(sx, sy, sw, sh, if settings_open { C_BRONZE_WELL } else { C_SLATE_2 });
        cv.stroke_rect(sx, sy, sw, sh, 1, if settings_open { C_BRONZE } else { C_BRONZE_DARK });
        let gear_col = if settings_open { C_BRONZE } else { Rgba([180, 184, 194, 255]) };
        cv.stroke_circle((sx + sw / 2) as f32, (sy + sh / 2) as f32, 4.2, 1.5, gear_col);
        cv.fill_rect(sx + sw / 2 - 1, sy + sh / 2 - 1, 2, 2, gear_col);
    }
    draw_chip_box(cv, ox + tb.btn_collapse.left.round() as i32, oy + tb.btn_collapse.top.round() as i32, tb.btn_collapse.width().round() as i32, tb.btn_collapse.height().round() as i32, "-", false);
    if let Some(cr) = tb.btn_close {
        draw_chip_box(cv, ox + cr.left.round() as i32, oy + cr.top.round() as i32, cr.width().round() as i32, cr.height().round() as i32, "×", false);
    }

    // 2. Hero strip (`y = 42, h = 30`)
    cv.fill_rect(ox + pad, oy + 42, 224, 30, C_SLATE_1);
    cv.stroke_rect(ox + pad, oy + 42, 224, 30, 1, C_BRONZE_DARK);
    if let Some(hid) = hero_db.hero_id_by_npc(&session.hero_npc) {
        if let Some(port) = decode_atlas_image(hero_atlas, hid) {
            cv.blit_rgba(&port, ox + pad + 4, oy + 43, 48, 27);
            cv.stroke_rect(ox + pad + 4, oy + 43, 48, 27, 1, C_BRONZE_DIM);
        }
    }
    let h_disp = db
        .hero(&session.hero_npc)
        .map(|h| hero_name(lang, &h.npc, &h.zh, &h.en))
        .unwrap_or_else(|| session.hero_npc.clone());
    cv.draw_text_clipped(&h_disp, ox + pad + 58, oy + 49, 146, 13.0, C_IVORY);
    cv.draw_text_centered("▾", ox + pad + 202, oy + 42, 18, 30, 11.0, Rgba([150, 154, 164, 255]));

    // 3. Archetype strip (2-row wrap, max 3 per row)
    let arch_bar_x = ox + pad;
    let arch_bar_max_w = (460 - pad * 2).max(240);
    let caps = &session.visible_archetypes;
    let max_per_row = 3usize;
    let row_h = 22i32;
    let row_gap = 4i32;
    let mut strip_bottom = oy + 78 + row_h;
    for (row_idx, chunk_start) in (0..caps.len()).step_by(max_per_row).take(2).enumerate() {
        let chunk_end = if row_idx == 1 {
            caps.len()
        } else {
            (chunk_start + max_per_row).min(caps.len())
        };
        let row_caps = &caps[chunk_start..chunk_end];
        let row_y = oy + 78 + (row_idx as i32) * (row_h + row_gap);
        strip_bottom = row_y + row_h;
        let seg_count = row_caps.len().max(1) as i32;
        let row_w = (seg_count * 126).clamp(112, arch_bar_max_w);
        let seg_w = (row_w - (seg_count - 1) * 2) / seg_count;
        for (idx, c) in row_caps.iter().enumerate() {
            let sx = arch_bar_x + (idx as i32) * (seg_w + 2);
            let active = c.id == session.selected_archetype_id;
            let lbl = format!("{} {}", archetype_name(lang, &c.id, &c.name_zh), format_share_int(c.clear_share));
            if c.is_aghanim {
                let bg = if active { Rgba([26, 38, 56, 255]) } else { Rgba([22, 31, 45, 255]) };
                let bdr = if active { Rgba([124, 178, 228, 255]) } else { Rgba([92, 138, 184, 255]) };
                let fg = if active { Rgba([176, 214, 248, 255]) } else { Rgba([148, 184, 218, 255]) };
                cv.fill_rect(sx, row_y, seg_w, row_h, bg);
                cv.stroke_rect(sx, row_y, seg_w, row_h, 1, bdr);
                let mut sz = if lang.is_zh() { 9.0 } else { 8.4 };
                while sz > 6.8 && cv.measure_text(&lbl, sz) > (seg_w - 4) as f32 {
                    sz -= 0.4;
                }
                cv.draw_text_centered(&lbl, sx, row_y, seg_w, row_h, sz, fg);
            } else {
                draw_chip_box(cv, sx, row_y, seg_w, row_h, &lbl, active);
            }
        }
    }

    // 4. Scrollable viewport content (`y = strip_bottom + 6 .. 572`)
    let mut cy = strip_bottom + 6;
    let max_y = oy + 572;

    // 4a. Playstyle guide
    let raw_guide = session.active_guide_zh(db).trim();
    if !raw_guide.is_empty() {
        let guide = archetype_guide(
            lang,
            &session.selected_archetype_id,
            raw_guide,
            session.selected_archetype.key(),
        );
        let box_h = 36i32;
        cv.fill_rect(ox + pad, cy, content_w, box_h, C_SLATE_1);
        cv.fill_rect(ox + pad, cy + 2, 2, box_h - 4, C_BRONZE);
        cv.draw_wrapped_text(&guide, ox + pad + 10, cy + 5, content_w - 16, 10.5, 14, 2, Rgba([216, 210, 197, 255]));
        cy += box_h + 6;
    }

    // 4b. Kits section header
    let total_starred = session.starred_count();
    let kits_hdr = if total_starred > 0 {
        format!(
            "{} · {}{total_starred}",
            tr(lang, UiKey::KitsSectionTitle),
            tr(lang, UiKey::LockedCountPrefix)
        )
    } else {
        tr(lang, UiKey::KitsSectionTitle).to_string()
    };
    cv.draw_text_clipped(&kits_hdr, ox + pad, cy + 2, content_w, 10.2, C_BRONZE);
    cy += 20;

    // 4c. 6-slot kit cards + optional expanded drawer
    for (kit_idx, kit) in session.board.kits.iter().enumerate() {
        if cy + 56 > max_y {
            break;
        }
        let is_exp = session.expanded_kit_idx == Some(kit_idx);
        cv.fill_rect(ox + pad, cy, content_w, 56, if kit.selected { C_BRONZE_WELL } else { C_SLATE_1 });
        cv.stroke_rect(ox + pad, cy, content_w, 56, 1, if kit.selected || is_exp { C_BRONZE } else { C_BRONZE_DIM });

        // Header row
        let hy = cy + 4;
        cv.draw_text_clipped(&format!("#{}", kit_idx + 1), ox + pad + 8, hy + 3, 24, 10.0, C_BRONZE);
        let wr_col = if kit_idx == 0 || kit.kit.pick_pct >= 20.0 { C_BRONZE } else { Rgba([232, 223, 206, 255]) };
        let wr_lbl = format_kit_clear_share(kit.kit.pick_pct, kit.kit.sample_n);
        let wr_w = (cv.measure_text(&wr_lbl, 11.0) + 6.0).clamp(64.0, 140.0) as i32;
        cv.draw_text_clipped(&wr_lbl, ox + pad + 32, hy + 2, wr_w, 11.0, wr_col);

        let right = ox + pad + content_w;
        let star_lbl = if kit.selected {
            tr(lang, UiKey::UnstarWholeKit)
        } else {
            tr(lang, UiKey::StarWholeKit)
        };
        draw_chip_box(cv, right - 84, hy, 56, 18, star_lbl, kit.selected);
        cv.draw_text_centered(if is_exp { "▴" } else { "▾" }, right - 24, hy, 20, 18, 10.0, if is_exp { C_BRONZE } else { Rgba([160, 164, 174, 255]) });

        // 6 clickable `66×26` slots
        let slot_x0 = ox + pad + 8;
        let slot_y = cy + 25;
        for (si, slot) in kit.slots.iter().take(6).enumerate() {
            let sx = slot_x0 + (si as i32) * 70;
            cv.fill_rect(sx, slot_y, 66, 26, if slot.starred { C_BRONZE_WELL } else { C_SLATE_2 });
            cv.stroke_rect(sx, slot_y, 66, 26, 1, if slot.starred { C_BRONZE } else { C_BRONZE_DARK });
            if let Some(ic) = decode_atlas_image(item_atlas, slot.icon_id) {
                cv.blit_rgba(&ic, sx + 2, slot_y + 1, 34, 24);
                cv.stroke_rect(sx + 2, slot_y + 1, 34, 24, 1, C_BRONZE_DIM);
            }
            let scol = if slot.starred { Rgba([232, 197, 116, 255]) } else { Rgba([110, 115, 125, 255]) };
            cv.draw_text_centered(if slot.starred { "★" } else { "☆" }, sx + 38, slot_y, 24, 26, 11.5, scol);
        }
        cy += 60;

        // Expanded drawer: uses REAL `slot.craft` from core `resolve_craft_tree` (all children + Alt variant button)
        if is_exp {
            let has_flex = !kit.flex_items.is_empty();
            let mut rows_h = 8;
            for slot in &kit.slots {
                rows_h += 18;
                rows_h += (slot.craft.root.children.len() as i32) * 15;
            }
            if has_flex {
                rows_h += 32;
            }
            let drawer_h = rows_h.min(max_y - cy - 4);
            if drawer_h > 40 {
                cv.fill_rect(ox + pad, cy, content_w, drawer_h, C_WELL);
                cv.stroke_rect(ox + pad, cy, content_w, drawer_h, 1, C_BRONZE_DIM);
                let mut ty = cy + 4;
                let limit_y = cy + drawer_h - if has_flex { 32 } else { 4 };
                for slot in &kit.slots {
                    if ty + 16 > limit_y {
                        break;
                    }
                    if let Some(ic) = decode_atlas_image(item_atlas, slot.icon_id) {
                        cv.blit_rgba(&ic, ox + pad + 8, ty + 1, 20, 14);
                    }
                    let nm = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
                    cv.draw_text_clipped(&nm, ox + pad + 32, ty + 2, 230, 9.8, if slot.starred { C_BRONZE } else { C_IVORY });
                    if slot.craft.variant_count > 1 {
                        let v_lbl = format!(
                            "{} {}/{}",
                            tr(lang, UiKey::AltRecipe),
                            slot.craft.variant_index + 1,
                            slot.craft.variant_count
                        );
                        draw_chip_box(cv, right - 122, ty, 64, 15, &v_lbl, true);
                    }
                    cv.draw_text_right(&format!("{}g", slot.cost), right - 8, ty + 2, 9.5, Rgba([150, 154, 164, 255]));
                    ty += 17;
                    for child in &slot.craft.root.children {
                        if ty + 14 > limit_y {
                            break;
                        }
                        cv.draw_text_clipped("└", ox + pad + 20, ty + 1, 12, 8.8, Rgba([115, 120, 130, 255]));
                        if child.icon_id > 0 {
                            if let Some(ic) = decode_atlas_image(item_atlas, child.icon_id) {
                                cv.blit_rgba(&ic, ox + pad + 32, ty, 18, 13);
                            }
                        }
                        let cen = db.item(&child.item_id).map(|i| i.en.as_str()).unwrap_or(&child.zh);
                        let cnm = if child.is_recipe_scroll {
                            lang.pick10(["卷轴", "卷軸", "Recipe", "Рецепт", "レシピ", "조합법", "Rezept", "Recette", "Receta", "Receita"]).to_string()
                        } else {
                            item_name(lang, &child.item_id, &child.zh, cen)
                        };
                        cv.draw_text_clipped(&cnm, ox + pad + 54, ty + 1, 270, 8.8, Rgba([185, 190, 198, 255]));
                        cv.draw_text_right(&format!("{}g", child.cost), right - 8, ty + 1, 8.5, C_BRONZE);
                        ty += 15;
                    }
                }
                if has_flex {
                    let fy = cy + drawer_h - 30;
                    cv.draw_text_clipped(tr(lang, UiKey::FlexDrawerLabel), ox + pad + 8, fy + 7, 42, 9.5, C_BRONZE);
                    for (fi, flex) in kit.flex_items.iter().take(3).enumerate() {
                        let fx = ox + pad + 52 + (fi as i32) * 124;
                        cv.fill_rect(fx, fy + 2, 120, 24, C_SLATE_2);
                        cv.stroke_rect(fx, fy + 2, 120, 24, 1, C_BRONZE_DARK);
                        if let Some(ic) = decode_atlas_image(item_atlas, flex.icon_id) {
                            cv.blit_rgba(&ic, fx + 2, fy + 3, 30, 22);
                        }
                        let fnm = item_name(lang, &flex.item_id, &flex.zh, &flex.en);
                        let sfn = truncate_chars(&fnm, if lang.is_zh() { 4 } else { 8 });
                        cv.draw_text_clipped(&sfn, fx + 35, fy + 8, 66, 8.5, C_IVORY);
                        cv.draw_text_centered(if flex.starred { "★" } else { "☆" }, fx + 101, fy + 2, 17, 24, 9.5, if flex.starred { C_BRONZE } else { Rgba([120, 124, 134, 255]) });
                    }
                }
                cy += drawer_h + 4;
            }
        }
    }

    // 5. Footer (`y = 576..600`)
    cv.fill_rect(ox, oy + 576, pw, 24, C_SLATE_1);
    cv.fill_rect(ox, oy + 576, pw, 1, C_BRONZE_DARK);
    let foot = lang.pick10([
        "等待商店", "等待商店", "Waiting for Shop", "Ожидание магазина", "ショップ待機中",
        "상점 대기 중", "Warte auf Shop", "En attente boutique", "Esperando tienda", "Aguardando loja",
    ]);
    cv.draw_text_clipped(foot, ox + 12, oy + 582, 220, 9.5, Rgba([130, 134, 144, 255]));

    // 6. Optional `[⚙]` 2×5 Settings Popover overlay
    if settings_open {
        let pop = SettingsPopoverLayout::anchored();
        let px0 = ox + pop.bounds.left as i32;
        let py0 = oy + pop.bounds.top as i32;
        let pw_p = pop.bounds.width() as i32;
        let ph_p = pop.bounds.height() as i32;
        cv.fill_rect(px0, py0, pw_p, ph_p, C_BG_OBSIDIAN);
        cv.stroke_rect(px0, py0, pw_p, ph_p, 1, C_BRONZE);

        cv.draw_text_clipped(tr(lang, UiKey::OpacityLabel), px0 + 12, py0 + 16, 66, 9.5, Rgba([150, 154, 164, 255]));
        for (idx, (r, key)) in [
            (pop.btn_opacity_standard, UiKey::OpacityStandard),
            (pop.btn_opacity_light, UiKey::OpacityLightGlass),
            (pop.btn_opacity_translucent, UiKey::OpacityTranslucent),
        ]
        .iter()
        .enumerate()
        {
            draw_chip_box(
                cv,
                ox + r.left as i32,
                oy + r.top as i32,
                r.width() as i32,
                r.height() as i32,
                tr(lang, *key),
                idx == 0,
            );
        }

        cv.draw_text_clipped(tr(lang, UiKey::LanguageLabel), px0 + 12, py0 + 40, 120, 9.5, Rgba([150, 154, 164, 255]));
        draw_chip_box(
            cv,
            ox + pop.btn_lang_auto.left as i32,
            oy + pop.btn_lang_auto.top as i32,
            pop.btn_lang_auto.width() as i32,
            pop.btn_lang_auto.height() as i32,
            tr(lang, UiKey::LanguageFollowSystem),
            true,
        );
        for (idx, &l) in Language::DISPLAY_ORDER.iter().enumerate() {
            let r = pop.btn_langs[idx];
            draw_chip_box(
                cv,
                ox + r.left as i32,
                oy + r.top as i32,
                r.width() as i32,
                r.height() as i32,
                l.native_label(),
                false,
            );
        }

        let draw_row_btn = |cv: &mut Canvas, r: dbt::core::ui_nav::NavRect, lbl: &str| {
            cv.fill_rect(ox + r.left as i32, oy + r.top as i32, r.width() as i32, r.height() as i32, C_SLATE_1);
            cv.stroke_rect(ox + r.left as i32, oy + r.top as i32, r.width() as i32, r.height() as i32, 1, C_BRONZE_DARK);
            cv.draw_text_clipped(lbl, ox + r.left as i32 + 8, oy + r.top as i32 + 6, r.width() as i32 - 16, 9.8, C_IVORY);
        };
        draw_row_btn(cv, pop.btn_combat_auto_collapse, tr(lang, UiKey::CombatAutoCollapse));
        draw_row_btn(cv, pop.btn_reset_panel, tr(lang, UiKey::ResetPanel));
        draw_row_btn(cv, pop.btn_refresh_meta, tr(lang, UiKey::RefreshMeta));
        draw_row_btn(cv, pop.btn_check_update, tr(lang, UiKey::CheckUpdates));
        draw_row_btn(cv, pop.btn_about, tr(lang, UiKey::AboutApp));
    }

    // Outer border
    cv.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DIM);
}

/// Render 2×2 multi-language Diff-5 Window 2 visual verification grid (`<= 1800px` wide).
pub fn cmd_render_n5_ui_grid(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::i18n::Language;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/verify_ui_grid.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let db_bytes = std::fs::read(repo_root.join("assets/midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&db_bytes)?;
    let meta_bytes = std::fs::read(repo_root.join("assets/meta_matrix.json"))
        .map_err(|e| format!("read meta_matrix.json: {e}"))?;
    let meta: dbt::core::model::MetaMatrix =
        serde_json::from_slice(&meta_bytes).map_err(|e| format!("parse meta_matrix: {e}"))?;
    let hero_db = HeroDb::from_matrix(meta);

    let hero_atlas_bytes = std::fs::read(repo_root.join("assets/hero_portraits.bin"))
        .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
    let hero_atlas = PortraitAtlas::parse(&hero_atlas_bytes)?;
    let item_atlas_bytes = std::fs::read(repo_root.join("assets/midway_items.bin"))
        .map_err(|e| format!("read midway_items.bin: {e}"))?;
    let item_atlas = PortraitAtlas::parse(&item_atlas_bytes)?;
    let brand_icon = std::fs::read(repo_root.join("assets/icon.png"))
        .ok()
        .and_then(|b| image::load_from_memory(&b).ok())
        .map(|im| im.to_rgba8());

    // Pick a rich hero whose default Diff-5 archetype has >= 2 kits, flex_items, and transitions.
    let hero_npc = db
        .raw
        .heroes
        .iter()
        .find(|h| {
            h.build_archetypes.first().is_some_and(|a| {
                a.kits.len() >= 2
                    && a.kits[0].flex_items.len() >= 2
                    && a.transitions.len() >= 2
            })
        })
        .map(|h| h.npc.clone())
        .unwrap_or_else(|| "npc_dota_hero_sniper".to_string());

    let mut sess_exp = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_exp.select_hero(&db, &hero_npc);
    if let Some(_first_kit) = sess_exp.board.kits.first().map(|k| k.kit.items.clone()) {
        sess_exp.select_kit(&db, 0);
    }
    sess_exp.expanded_kit_idx = Some(0);

    let mut sess_compact = sess_exp.clone();
    sess_compact.expanded_kit_idx = None;

    let mut sess_aghanim = sess_compact.clone();
    sess_aghanim.mark_rubick_stage1_seen(&db);

    // 3×2 grid (6 tiles): 3 * 460 + 4 * 16 = 1444px wide (<= 1800px), 2 * (600 + 26) + 3 * 16 = 1300px tall
    let w = 1444u32;
    let h = 1300u32;
    let mut cv = Canvas::new(w, h, C_BG_OUTER)?;

    let tiles: [(&str, Language, &MidwaySession, bool, i32, i32); 6] = [
        ("1. zh-CN · 六件套展开(真3件配方+变体/替补)", Language::ZhCn, &sess_exp, false, 16, 38),
        ("2. zh-TW · 繁體設定彈窗(無殘留簡體/無教程)", Language::ZhTw, &sess_compact, true, 492, 38),
        ("3. en-US · Stage 1 Rubick -> Aghanim Capsule (Manual)", Language::EnUs, &sess_aghanim, false, 968, 38),
        ("4. ru-RU · Длинные кнопки (Ярмарка/Поверх)", Language::RuRu, &sess_compact, false, 16, 680),
        ("5. fr-FR · Boutons dynamiques (Épingler)", Language::FrFr, &sess_compact, false, 492, 680),
        ("6. ja-JP · 6枠ビルドと繋ぎ装備", Language::JaJp, &sess_compact, false, 968, 680),
    ];

    for (title, lang, sess, settings_open, ox, oy) in tiles {
        cv.draw_text_clipped(title, ox, oy - 22, 460, 12.0, C_BRONZE);
        draw_n5_window2_tile(
            &mut cv,
            ox,
            oy,
            lang,
            &db,
            &hero_db,
            sess,
            &hero_atlas,
            &item_atlas,
            brand_icon.as_ref(),
            settings_open,
        );
    }

    cv.img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered Diff-5 10-language UI verification grid: {} ({}x{}, hero={})",
        out_path.display(),
        w,
        h,
        hero_npc
    );
    Ok(())
}

/// Render the 6-panel v0.3.1 hotfix verification grid (`<= 1800px` wide) covering:
/// 1) Real 4K Lobby (图 A): 0 overlays
/// 2) Real 4K In-Game 8×8 Perk Modal (图 B): 64-node alignment + 8 lit nodes + 30 pts + clean top-left pill
/// 3) Real 4K Pogo Free 3-Pick (图 C): 0 skip + relative best pick
/// 4) Real 4K Asmodeal 2-Card Trade (图 D): both cards detected with clear advice
/// 5) Real 4K Shop (图 E): 0 SuggestPin / 0 false highlight on Fluffy Hat & Morbid Mask
/// 6) Lina Window 2 dual archetypes (`物理炽魂` vs `法核炽魂`) + `满装/占比` labels + single-box `+` skill-up
pub fn cmd_render_v031_verify(root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::i18n::Language;
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::{
        apply_archetype_reward_deltas, build_mom_overlay_scene_full, MomVisionEngine,
    };
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::shop::HighlightKind;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v031/verify_v031_grid.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("models"));
    let db = MidwayDb::from_json(
        &std::fs::read(root.join("assets/midway_data.json")).map_err(|e| e.to_string())?,
    )?;
    let meta: dbt::core::model::MetaMatrix = serde_json::from_slice(
        &std::fs::read(root.join("assets/meta_matrix.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let hero_db = HeroDb::from_matrix(meta);
    let hero_atlas_bytes =
        std::fs::read(root.join("assets/hero_portraits.bin")).map_err(|e| e.to_string())?;
    let hero_atlas = PortraitAtlas::parse(&hero_atlas_bytes)?;
    let item_atlas_bytes =
        std::fs::read(root.join("assets/midway_items.bin")).map_err(|e| e.to_string())?;
    let item_atlas = PortraitAtlas::parse(&item_atlas_bytes)?;
    let brand_icon = std::fs::read(root.join("assets/icon.png"))
        .ok()
        .and_then(|b| image::load_from_memory(&b).ok())
        .map(|im| im.to_rgba8());
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let media_base = std::env::var("FULCRUM_VERIFY_FIXTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("target/verify_fixtures"));
    let img_a_path = media_base.join("v031_case_a.png");
    let img_b_path = media_base.join("v031_case_b.png");
    let img_c_path = media_base.join("v031_case_c.png");
    let img_d_path = media_base.join("v031_case_d.png");
    let img_e_path = media_base.join("v031_case_e.png");

    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    let lina_ctx = Ctx {
        hero: "npc_dota_hero_lina".to_string(),
        diff: 5,
        round: 2,
        bag: vec!["item_power_treads".to_string()],
        gold: 349,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };

    // Panel 1: Image A (Lobby) — must produce 0 overlays
    let img_a = image::open(&img_a_path).map_err(|e| format!("open A: {e}"))?.to_rgba8();
    let shot_a = Shot::from_rgba_scaled(img_a.width(), img_a.height(), img_a.as_raw(), 0);
    let res_a = engine.analyze_shot_with_skill_points(&shot_a, &lina_ctx, 1.0, false)?;
    if res_a.shop.open
        || res_a.reward.is_some()
        || res_a.hero_pick_scan.is_some()
        || res_a.perk_modal_scan.is_some()
        || res_a.socket_picker_scan.is_some()
    {
        return Err(format!(
            "Panel 1 (Lobby A) MUST emit 0 overlays! shop={} reward={} hero_pick={} perk={} socket={}",
            res_a.shop.open,
            res_a.reward.is_some(),
            res_a.hero_pick_scan.is_some(),
            res_a.perk_modal_scan.is_some(),
            res_a.socket_picker_scan.is_some()
        ));
    }
    let panel1 = render_overlay_1080(&img_a, &dbt::core::midway::shop::OverlayScene::default())?;

    // Panel 2: Image B (In-Game 8×8 Perk Modal)
    let img_b = image::open(&img_b_path).map_err(|e| format!("open B: {e}"))?.to_rgba8();
    let shot_b = Shot::from_rgba_scaled(img_b.width(), img_b.height(), img_b.as_raw(), 0);
    let res_b = engine.analyze_shot_with_skill_points(&shot_b, &lina_ctx, 1.0, false)?;
    let perk_b = res_b
        .perk_modal_scan
        .as_ref()
        .ok_or("Panel 2 (In-Game 8x8 Perk Modal B) failed to detect perk modal")?;
    let lit_sum: u32 = perk_b.lit_per_row.iter().map(|&v| v as u32).sum();
    if perk_b.lit_per_row[0] != 4 || perk_b.lit_per_row[1] != 4 || perk_b.available_points != 30 {
        return Err(format!(
            "Panel 2 (Perk B) mismatch: lit={:?} (sum={}) avail={}",
            perk_b.lit_per_row, lit_sum, perk_b.available_points
        ));
    }
    let mut sess_b = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_b.select_hero(&db, "npc_dota_hero_lina");
    sess_b.apply_mom_analysis(&db, res_b, 1000);
    let panel2_full = render_overlay_1080(&img_b, &sess_b.overlay)?;
    // Crop tightly around the 8x8 modal (`x: 340..1580, y: 120..880`) so 64 circles & pill are crystal-clear
    let panel2 = image::imageops::crop_imm(&panel2_full, 340, 120, 1240, 760).to_image();

    // Panel 3: Image C (Pogo free 3-pick)
    let img_c = image::open(&img_c_path).map_err(|e| format!("open C: {e}"))?.to_rgba8();
    let shot_c = Shot::from_rgba_scaled(img_c.width(), img_c.height(), img_c.as_raw(), 0);
    let mut res_c = engine.analyze_shot_with_skill_points(&shot_c, &lina_ctx, 1.0, false)?;
    let mut rew_c = res_c
        .reward
        .take()
        .ok_or("Panel 3 (Pogo C) failed to detect reward")?;
    apply_archetype_reward_deltas(&db, "npc_dota_hero_lina", "lina_phys_fiery", &mut rew_c);
    if rew_c.skip || rew_c.pick_idx.is_none() || rew_c.cards.len() < 2 {
        return Err(format!("Panel 3 (Pogo C) invalid reward: {:?}", rew_c));
    }
    let scene_c = dbt::core::midway::shop::OverlayScene {
        reward: Some(rew_c.clone()),
        ..Default::default()
    };
    let panel3_full = render_overlay_1080(&img_c, &scene_c)?;
    let panel3 = image::imageops::crop_imm(&panel3_full, 360, 220, 1240, 700).to_image();

    // Panel 4: Image D (Asmodeal 2-card trade)
    let img_d = image::open(&img_d_path).map_err(|e| format!("open D: {e}"))?.to_rgba8();
    let shot_d = Shot::from_rgba_scaled(img_d.width(), img_d.height(), img_d.as_raw(), 0);
    let mut res_d = engine.analyze_shot_with_skill_points(&shot_d, &lina_ctx, 1.0, false)?;
    let mut rew_d = res_d
        .reward
        .take()
        .ok_or("Panel 4 (Asmodeal D) failed to detect 2-card reward")?;
    apply_archetype_reward_deltas(&db, "npc_dota_hero_lina", "lina_phys_fiery", &mut rew_d);
    if rew_d.cards.len() != 2 || rew_d.npc_zh != "阿斯摩蒂尔" {
        return Err(format!("Panel 4 (Asmodeal D) unexpected reward: {:?}", rew_d));
    }
    let scene_d = dbt::core::midway::shop::OverlayScene {
        reward: Some(rew_d.clone()),
        ..Default::default()
    };
    let panel4_full = render_overlay_1080(&img_d, &scene_d)?;
    let panel4 = image::imageops::crop_imm(&panel4_full, 460, 220, 1140, 680).to_image();

    // Panel 5: Image E (Shop — 0 SuggestPin & 0 false highlight on Fluffy Hat & Morbid Mask)
    let img_e = image::open(&img_e_path).map_err(|e| format!("open E: {e}"))?.to_rgba8();
    let shot_e = Shot::from_rgba_scaled(img_e.width(), img_e.height(), img_e.as_raw(), 0);
    let t_shop_e = std::time::Instant::now();
    let res_e = engine.analyze_shot_with_skill_points(&shot_e, &lina_ctx, 1.0, false)?;
    let shop_e_ms = t_shop_e.elapsed().as_millis();
    println!("Panel 5 (Shop E) single-frame analysis elapsed: {shop_e_ms}ms (downsampled {}x{})", shot_e.w, shot_e.h);
    let mut sess_e = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_e.select_hero(&db, "npc_dota_hero_lina");
    if let Some(_first_kit) = sess_e.board.kits.first().map(|k| k.kit.items.clone()) {
        sess_e.select_kit(&db, 0);
    }
    let scene_e = build_mom_overlay_scene_full(
        &res_e,
        &db,
        &sess_e.board,
        &lina_ctx.bag,
        349,
        true,
        0,
        None,
        2,
        5,
        &[],
        Some(2),
    );
    let part_pins: Vec<_> = scene_e
        .boxes
        .iter()
        .filter(|b| b.kind == HighlightKind::SuggestPin && b.rect.y > 0.28)
        .collect();
    if !part_pins.is_empty() {
        return Err(format!(
            "Panel 5 (Shop E) MUST emit 0 SuggestPin on ordinary parts, got: {:?}",
            part_pins
        ));
    }
    let hv_augs: Vec<_> = scene_e
        .boxes
        .iter()
        .filter(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.x > 0.62)
        .collect();
    if !hv_augs.is_empty() {
        return Err(format!(
            "Panel 5 (Shop E) MUST emit 0 HighValueAugment on Fluffy Hat/Morbid Mask, got: {:?}",
            hv_augs
        ));
    }
    let panel5_full = render_overlay_1080(&img_e, &scene_e)?;
    let panel5 = image::imageops::crop_imm(&panel5_full, 280, 70, 1260, 860).to_image();

    // Panel 6: Lina Window 2 (dual archetypes + `满装/占比`) + Single-Box `+` Skill-Up crop
    let mut sess_lina = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_lina.select_hero(&db, "npc_dota_hero_lina");
    if let Some(_first_kit) = sess_lina.board.kits.first().map(|k| k.kit.items.clone()) {
        sess_lina.select_kit(&db, 0);
    }
    let mut win2_cv = Canvas::new(460, 600, C_BG_OUTER)?;
    draw_n5_window2_tile(
        &mut win2_cv,
        0,
        0,
        Language::ZhCn,
        &db,
        &hero_db,
        &sess_lina,
        &hero_atlas,
        &item_atlas,
        brand_icon.as_ref(),
        false,
    );

    // Also render real 4K Oracle Lv1 single-box `+` skill-up crop if fixture is present
    let oracle_4k_path = fixture_path("v0212_oracle_skill_4k.png");
    let skill_crop_opt = if oracle_4k_path.is_file() {
        let oracle_rgba = image::open(&oracle_4k_path)
            .map_err(|e| format!("open oracle 4k: {e}"))?
            .to_rgba8();
        let oracle_shot = Shot::from_rgba_scaled(
            oracle_rgba.width(),
            oracle_rgba.height(),
            oracle_rgba.as_raw(),
            0,
        );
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
        let oracle_res = engine.analyze_shot_with_skill_points(&oracle_shot, &oracle_ctx, 1.0, true)?;
        let gsi_json = serde_json::json!({
            "map": { "customgamename": "dark_carnival", "game_state": "DOTA_GAMERULES_STATE_PRE_GAME", "matchid": "0" },
            "hero": { "id": 111, "name": "npc_dota_hero_oracle", "level": 1, "alive": true, "permanent_buffs": { "modifier_item_dark_carnival_relic_false_prophets_manuscripts": {} } },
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
        let snap = dbt::core::gsi::parse_gsi_payload(gsi_json.to_string().as_bytes(), &hero_db)?;
        let mut sess_or = MidwaySession::new(&db, BTreeMap::new(), false);
        sess_or.apply_gsi(&db, &snap, 1000);
        sess_or.apply_mom_analysis(&db, oracle_res, 1100);
        let full_or = render_overlay_1080(&oracle_rgba, &sess_or.overlay)?;
        Some(image::imageops::crop_imm(&full_or, 640, 860, 620, 220).to_image())
    } else {
        None
    };

    // Stitch into crisp 3×2 grid: tile_w = 576, tile_h = 360 -> total 1776 × 812 (<= 1800px wide!)
    let tile_w = 576u32;
    let tile_h = 360u32;
    let pad = 12u32;
    let hdr_h = 26u32;
    let grid_w = tile_w * 3 + pad * 4; // 1776 <= 1800
    let grid_h = (tile_h + hdr_h) * 2 + pad * 3; // 808
    let mut grid = Canvas::new(grid_w, grid_h, C_BG_OUTER)?;

    let place_tile = |grid: &mut Canvas, col: u32, row: u32, title: &str, img: &RgbaImage| {
        let ox = (pad + col * (tile_w + pad)) as i32;
        let oy = (pad + row * (tile_h + hdr_h + pad)) as i32;
        grid.draw_text_clipped(title, ox, oy + 4, tile_w as i32, 12.0, C_BRONZE);
        let resized = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(tile_w, tile_h, FilterType::Lanczos3)
            .to_rgba8();
        grid.blit_rgba(&resized, ox, oy + hdr_h as i32, tile_w, tile_h);
        grid.stroke_rect(ox, oy + hdr_h as i32, tile_w as i32, tile_h as i32, 1, C_BRONZE_DIM);
    };

    place_tile(&mut grid, 0, 0, "1. 图A 主菜单大厅 · PASS (0 叠加层 / 0 误弹)", &panel1);
    place_tile(&mut grid, 1, 0, "2. 图B 局内8×8升级树 · 64格精确对齐 + 8已亮 + 剩30点", &panel2);
    place_tile(&mut grid, 2, 0, "3. 图C 波戈免费三选一 · 0跳过 + 相对比优首选", &panel3);
    place_tile(&mut grid, 0, 1, "4. 图D 阿斯摩蒂尔2卡交易 · 准确检出2卡", &panel4);
    place_tile(&mut grid, 1, 1, "5. 图E 商店 · 普通小件0锁列0误亮 + 中间成品正常", &panel5);

    // Tile 6 composite: left = Lina Window 2 (276x360), right = single-box `+` skill-up + magic archetype preview
    let ox6 = (pad + 2 * (tile_w + pad)) as i32;
    let oy6 = (pad + (tile_h + hdr_h + pad)) as i32;
    grid.draw_text_clipped(
        "6. 莉娜物理/法核双流派 + 满装/占比标签 + 单框`+`加点",
        ox6,
        oy6 + 4,
        tile_w as i32,
        12.0,
        C_BRONZE,
    );
    let body_y6 = oy6 + hdr_h as i32;
    grid.fill_rect(ox6, body_y6, tile_w as i32, tile_h as i32, C_BG_OUTER);
    let win2_scaled = DynamicImage::ImageRgba8(win2_cv.img)
        .resize_exact(276, 360, FilterType::Lanczos3)
        .to_rgba8();
    grid.blit_rgba(&win2_scaled, ox6, body_y6, 276, 360);
    // Right top: Lina Magic archetype preview (292x228)
    let mut sess_lina_m = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_lina_m.select_hero(&db, "npc_dota_hero_lina");
    sess_lina_m.select_archetype_id(&db, "lina_magic_fiery");
    let mut win2_m_cv = Canvas::new(460, 360, C_BG_OUTER)?;
    draw_n5_window2_tile(
        &mut win2_m_cv,
        0,
        0,
        Language::ZhCn,
        &db,
        &hero_db,
        &sess_lina_m,
        &hero_atlas,
        &item_atlas,
        brand_icon.as_ref(),
        false,
    );
    let win2_m_scaled = DynamicImage::ImageRgba8(win2_m_cv.img)
        .resize_exact(292, 228, FilterType::Lanczos3)
        .to_rgba8();
    grid.blit_rgba(&win2_m_scaled, ox6 + 282, body_y6, 292, 228);
    // Right bottom: Single-box `+` skill-up crop (292x126)
    if let Some(sk) = skill_crop_opt {
        let sk_scaled = DynamicImage::ImageRgba8(sk)
            .resize_exact(292, 126, FilterType::Lanczos3)
            .to_rgba8();
        grid.blit_rgba(&sk_scaled, ox6 + 282, body_y6 + 234, 292, 126);
        grid.stroke_rect(ox6 + 282, body_y6 + 234, 292, 126, 1, C_BRONZE);
    }
    grid.stroke_rect(ox6, body_y6, tile_w as i32, tile_h as i32, 1, C_BRONZE_DIM);

    grid.img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.3.1 6-panel verification grid: {} ({}x{})",
        out_path.display(),
        grid_w,
        grid_h
    );

    // Fix 12 & 13 real 4K Hoodwink shop regression (slot6 backpack Mithril Hammer -> Craftable Maelstrom 909g)
    let hw_path = media_base.join("v031_hoodwink_4k.png");
    if hw_path.exists() {
        let img_hw = image::open(&hw_path).map_err(|e| format!("open hw: {e}"))?.to_rgba8();
        let shot_hw = Shot::from_rgba_scaled(img_hw.width(), img_hw.height(), img_hw.as_raw(), 0);
        let hw_bag = vec![
            "item_power_treads".to_string(),
            "item_dc_ballista".to_string(),
            "item_desolator".to_string(),
            "item_greater_crit".to_string(),
            "item_dragon_lance".to_string(),
            "item_hyperstone".to_string(),
            "item_mithril_hammer".to_string(),
            "item_gloves".to_string(),
        ];
        let hw_ctx = Ctx {
            hero: "npc_dota_hero_hoodwink".to_string(),
            diff: 5,
            round: 9,
            bag: hw_bag.clone(),
            gold: 982,
            factor: 1.0,
            cap: 9,
            ..Default::default()
        };
        let t_hw = std::time::Instant::now();
        let res_hw = engine.analyze_shot_with_skill_points(&shot_hw, &hw_ctx, 1.0, false)?;
        let hw_ms = t_hw.elapsed().as_millis();
        let mut sess_hw = MidwaySession::new(&db, BTreeMap::new(), false);
        sess_hw.select_hero(&db, "npc_dota_hero_hoodwink");
        sess_hw.select_archetype_id(&db, "hoodwink_phys_acorn");
        if let Some(_mj_kit) = sess_hw
            .board
            .kits
            .iter()
            .find(|k| k.kit.items.iter().any(|id| id == "item_mjollnir"))
            .map(|k| k.kit.items.clone())
        {
            sess_hw.select_kit(&db, 0);
        }
        let scene_hw = build_mom_overlay_scene_full(
            &res_hw,
            &db,
            &sess_hw.board,
            &hw_bag,
            982,
            true,
            0,
            None,
            9,
            5,
            &[],
            Some(3),
        );
        println!(
            "Hoodwink 4K craft test ({hw_ms}ms): craft={:?} craft_ids={:?} boxes={:?}",
            res_hw.shop.craft, res_hw.shop.craft_ids, scene_hw.boxes
        );
        let has_maelstrom_craft = scene_hw.boxes.iter().any(|b| {
            b.kind == HighlightKind::PrimaryBuy
                && matches!(b.tag, dbt::core::midway::shop::OverlayTag::Finish(_))
        });
        if !has_maelstrom_craft {
            return Err(format!(
                "Hoodwink 4K craft test FAILED: missing craftable Maelstrom Finish box! craft={:?} craft_ids={:?} boxes={:?}",
                res_hw.shop.craft, res_hw.shop.craft_ids, scene_hw.boxes
            ));
        }
        let has_false_blades_of_attack = scene_hw
            .boxes
            .iter()
            .any(|b| b.kind == HighlightKind::PrimaryBuy && b.cursed);
        if has_false_blades_of_attack {
            return Err(format!(
                "Hoodwink 4K craft test FAILED: false highlight on Blades of Attack / cursed augment! boxes={:?}",
                scene_hw.boxes
            ));
        }
        let hw_full = render_overlay_1080(&img_hw, &scene_hw)?;
        let hw_out = out_path.parent().unwrap().join("verify_v031_hoodwink_craft.png");
        let hw_scaled = DynamicImage::ImageRgba8(hw_full)
            .resize(1600, 900, FilterType::Lanczos3)
            .to_rgba8();
        hw_scaled
            .save(&hw_out)
            .map_err(|e| format!("save {}: {e}", hw_out.display()))?;
        println!(
            "Rendered Fix 12/13 Hoodwink 4K verification: {} (1600x900)",
            hw_out.display()
        );
    }
    Ok(())
}

/// Render the v0.3.2 4-panel verification grid (`<= 1800px` wide) to
/// `<out-dir>/verify_v032_grid.png`:
/// 1) Real 4K Venomancer Shop (205g -> right-side 2400g legendary `item_active_bonus` SuggestPin, 0 Arcane Boots)
/// 2) Real 4K Dawnbreaker Shop (1-2 678g -> clean empty shop `本轮无目标 · 建议攒钱` pill)
/// 3) Real 4K Dawnbreaker Shop (2-3 1750g -> purchased-dimmed right Augment filter + scroll-faded parts)
/// 4) Real 4K Dawnbreaker Grand Finale Doozy (4424g -> Echo Sabre charge synergy + pure Chinese Augment Amplifier)
pub fn cmd_render_v032_verify(root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::mom::build::Ctx;
    use dbt::core::midway::mom_engine::{build_mom_overlay_scene_full, MomVisionEngine};
    use dbt::core::midway::mom_place::Shot;
    use dbt::core::midway::shop::HighlightKind;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/verify/v032/verify_v032_grid.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let fixtures_dir = std::env::var("FULCRUM_VERIFY_FIXTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("target/verify_fixtures"));

    let models_dir = std::env::var("FULCRUM_MODELS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("models"));
    let db = MidwayDb::from_json(
        &std::fs::read(root.join("assets/midway_data.json")).map_err(|e| e.to_string())?,
    )?;
    let engine = MomVisionEngine::load_from_dir(&models_dir)?;

    let render_overlay_1080 = |bg: &RgbaImage,
                               scene: &dbt::core::midway::shop::OverlayScene|
     -> Result<RgbaImage, String> {
        let dip_w = 1920u32;
        let dip_h = 1080u32;
        let scale = bg.width() as f32 / dip_w as f32;
        let mut c = Canvas::new(dip_w, dip_h, C_BG_OUTER)?;
        c.img = DynamicImage::ImageRgba8(bg.clone())
            .resize_exact(dip_w, dip_h, FilterType::Lanczos3)
            .to_rgba8();
        render_midway_overlay_exact(&mut c, scene, bg.width(), bg.height(), scale);
        Ok(c.img)
    };

    // Panel 1: Real 4K Venomancer Shop (205g, right-side 2400g legendary item_active_bonus -> SuggestPin, 0 Arcane Boots!)
    let venom_path = fixtures_dir.join("v032_venomancer_4k.png");
    let img_v = image::open(&venom_path)
        .map_err(|e| format!("open venom 4k: {e}"))?
        .to_rgba8();
    let shot_v = Shot::from_rgba_scaled(img_v.width(), img_v.height(), img_v.as_raw(), 0);
    let v_bag = vec![
        "item_arcane_boots".to_string(),
        "item_veil_of_discord".to_string(),
        "item_kaya".to_string(),
        "item_wind_lace".to_string(),
        "item_blade_of_alacrity".to_string(),
    ];
    let v_ctx = Ctx {
        hero: "npc_dota_hero_venomancer".to_string(),
        diff: 6,
        round: 8,
        bag: v_bag.clone(),
        gold: 205,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let res_v = engine.analyze_shot_with_skill_points(&shot_v, &v_ctx, 1.0, false)?;
    let mut sess_v = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_v.select_hero(&db, "npc_dota_hero_venomancer");
    if let Some(_k0) = sess_v.board.kits.first().map(|k| k.kit.items.clone()) {
        sess_v.select_kit(&db, 0);
    }
    let scene_v = build_mom_overlay_scene_full(
        &res_v,
        &db,
        &sess_v.board,
        &v_bag,
        205,
        true,
        0,
        None,
        8,
        6,
        &[],
        Some(3),
    );
    println!("=== [1/3] Venomancer 4K (205g) ===");
    println!(
        "  unread={} aug_pin={:?} cols={} offers={:?}",
        res_v.shop.unread, res_v.shop.aug_pin, res_v.shop.cols.len(), res_v.shop.offers
    );
    for (ci, c) in res_v.shop.cols.iter().enumerate() {
        println!(
            "    col[{ci}]: id={:?} total={} pinned={:?} parts={:?}",
            c.id, c.total, c.pinned, c.parts
        );
    }
    println!("  boxes={:?}", scene_v.boxes);
    let _aug_pin = scene_v
        .boxes
        .iter()
        .find(|b| b.kind == HighlightKind::SuggestPin && b.rect.x > 0.62)
        .ok_or_else(|| {
            format!(
                "Venomancer 4K FAILED: missing right-side SuggestPin for 2400g item_active_bonus! boxes={:?}",
                scene_v.boxes
            )
        })?;
    let panel1_full = render_overlay_1080(&img_v, &scene_v)?;
    let panel1 = image::imageops::crop_imm(&panel1_full, 280, 70, 1280, 860).to_image();

    // Panel 2: Real 4K Dawnbreaker Shop (1-2 678g -> clean empty shop `本轮无目标 · 建议攒钱`)
    let db_path = fixtures_dir.join("v032_dawnbreaker_1_2_4k.png");
    let img_d = image::open(&db_path)
        .map_err(|e| format!("open dawnbreaker 4k: {e}"))?
        .to_rgba8();
    let shot_d = Shot::from_rgba_scaled(img_d.width(), img_d.height(), img_d.as_raw(), 0);
    let d_bag = vec![
        "item_boots".to_string(),
        "item_dark_carnival_tome_of_aghanim".to_string(),
    ];
    let d_ctx = Ctx {
        hero: "npc_dota_hero_dawnbreaker".to_string(),
        diff: 6,
        round: 2,
        bag: d_bag.clone(),
        gold: 678,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let res_d = engine.analyze_shot_with_skill_points(&shot_d, &d_ctx, 1.0, false)?;
    let mut sess_d = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_d.select_hero(&db, "npc_dota_hero_dawnbreaker");
    if let Some(_k0) = sess_d.board.kits.first().map(|k| k.kit.items.clone()) {
        sess_d.select_kit(&db, 0);
    }
    let scene_d = build_mom_overlay_scene_full(
        &res_d,
        &db,
        &sess_d.board,
        &d_bag,
        678,
        true,
        0,
        None,
        2,
        6,
        &[],
        Some(3),
    );
    println!("=== [2/3] Dawnbreaker 4K (1-2 678g) ===");
    println!(
        "  unread={} aug_pin={:?} cols={} offers={:?} save_for_item_id={:?}",
        res_d.shop.unread, res_d.shop.aug_pin, res_d.shop.cols.len(), res_d.shop.offers, scene_d.save_for_item_id
    );
    for (ci, c) in res_d.shop.cols.iter().enumerate() {
        println!(
            "    col[{ci}]: id={:?} total={} pinned={:?} parts={:?}",
            c.id, c.total, c.pinned, c.parts
        );
    }
    println!("  boxes={:?}", scene_d.boxes);
    if res_d.shop.offers.is_empty() {
        return Err("Dawnbreaker 1-2 678g FAILED: unpurchased right-side offers were falsely filtered as dimmed!".to_string());
    }
    if scene_d.save_for_item_id.is_none() || !scene_d.boxes.is_empty() {
        return Err(format!(
            "Dawnbreaker 1-2 678g FAILED: expected clean empty shop with save_for_item_id and 0 boxes (T2 Uncommon 1000g must NOT SuggestPin), got save_for_item_id={:?} boxes={:?}",
            scene_d.save_for_item_id, scene_d.boxes
        ));
    }
    let panel2_full = render_overlay_1080(&img_d, &scene_d)?;
    let panel2 = image::imageops::crop_imm(&panel2_full, 280, 70, 1280, 860).to_image();

    // Panel 3: Real 4K Dawnbreaker 2-3 (1750g) — purchased right-side Augment (`物品主动技能 500`)
    // MUST be filtered (0 right-side highlight), while all 4+ unpurchased column parts
    // (铁意头盔 975, 食人魔之斧 1000, 玄冥盾牌 675, and scroll-faded 攻击之爪 560) MUST stay highlighted!
    let db23_path = fixtures_dir.join("v032_dawnbreaker_2_3_4k.png");
    let img_d23 = image::open(&db23_path)
        .map_err(|e| format!("open dawnbreaker 2-3 4k: {e}"))?
        .to_rgba8();
    let shot_d23 = Shot::from_rgba_scaled(img_d23.width(), img_d23.height(), img_d23.as_raw(), 0);
    let d23_bag = vec![
        "item_phase_boots".to_string(),
        "item_desolator".to_string(),
        "item_armlet".to_string(),
        "item_oblivion_staff".to_string(),
        "item_broadsword".to_string(),
    ];
    let d23_ctx = Ctx {
        hero: "npc_dota_hero_dawnbreaker".to_string(),
        diff: 7,
        round: 8,
        bag: d23_bag.clone(),
        gold: 1750,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let res_d23 = engine.analyze_shot_with_skill_points(&shot_d23, &d23_ctx, 1.0, false)?;
    let scene_d23 = build_mom_overlay_scene_full(
        &res_d23,
        &db,
        &sess_d.board,
        &d23_bag,
        1750,
        true,
        0,
        None,
        8,
        7,
        &[],
        Some(3),
    );
    println!("=== [3/4] Dawnbreaker 4K (2-3 1750g) ===");
    println!(
        "  unread={} aug_pin={:?} cols={} offers={:?} craft_ids={:?}",
        res_d23.shop.unread, res_d23.shop.aug_pin, res_d23.shop.cols.len(), res_d23.shop.offers, res_d23.shop.craft_ids
    );
    for (ci, c) in res_d23.shop.cols.iter().enumerate() {
        println!(
            "    col[{ci}]: id={:?} total={} pinned={:?} parts={:?}",
            c.id, c.total, c.pinned, c.parts
        );
    }
    println!("  boxes={:?}", scene_d23.boxes);
    let right_aug_boxes: Vec<_> = scene_d23
        .boxes
        .iter()
        .filter(|b| b.rect.x > 0.62 && b.rect.y < 0.30)
        .collect();
    if !right_aug_boxes.is_empty() {
        return Err(format!(
            "Dawnbreaker 2-3 1750g FAILED: purchased dimmed right-side Augment was NOT filtered! boxes={:?}",
            right_aug_boxes
        ));
    }
    let col_part_boxes: Vec<_> = scene_d23
        .boxes
        .iter()
        .filter(|b| {
            b.rect.x < 0.62
                && matches!(
                    b.kind,
                    HighlightKind::PrimaryBuy
                )
        })
        .collect();
    if col_part_boxes.len() < 4 {
        return Err(format!(
            "Dawnbreaker 2-3 1750g FAILED: expected >= 4 highlighted column parts (incl. scroll-faded Blades of Attack 560), got {}: {:?}",
            col_part_boxes.len(),
            col_part_boxes
        ));
    }
    let panel3_full = render_overlay_1080(&img_d23, &scene_d23)?;
    let panel3 = image::imageops::crop_imm(&panel3_full, 280, 70, 1280, 860).to_image();

    // Panel 4: Real 4K Dawnbreaker Grand Finale Doozy (`超绝蛙`, 4424g, holding Echo Sabre in bag!)
    // - Card 1 `+1 物品充能强化` MUST be recognized & highlighted #1 (`必选充能→回音战刃`)!
    // - Card 2 `强化增幅` MUST be clean Chinese (zero English leak like `makes your augments`) & positive!
    // - Card 3 `离开` MUST NOT be highlighted as `pick_idx`!
    let doozy_path = fixtures_dir.join("v032_dawnbreaker_doozy_4k.png");
    let img_dz = image::open(&doozy_path)
        .map_err(|e| format!("open dawnbreaker doozy 4k: {e}"))?
        .to_rgba8();
    let shot_dz = Shot::from_rgba_scaled(img_dz.width(), img_dz.height(), img_dz.as_raw(), 0);
    let dz_bag = vec![
        "item_phase_boots".to_string(),
        "item_echo_sabre".to_string(),
        "item_watchers_gaze".to_string(),
        "item_assault".to_string(),
        "item_satanic".to_string(),
        "item_greater_crit".to_string(),
    ];
    let dz_ctx = Ctx {
        hero: "npc_dota_hero_dawnbreaker".to_string(),
        diff: 7,
        round: 14,
        bag: dz_bag.clone(),
        gold: 4424,
        factor: 1.0,
        cap: 9,
        ..Default::default()
    };
    let mut res_dz = engine.analyze_shot_with_skill_points(&shot_dz, &dz_ctx, 1.0, false)?;
    let starred_set: std::collections::HashSet<String> = sess_d
        .board
        .kits
        .first()
        .map(|k| k.kit.items.iter().cloned().collect())
        .unwrap_or_default();
    if let Some(ref mut rew) = res_dz.reward {
        dbt::core::midway::mom_engine::apply_archetype_reward_deltas_with_ctx(
            &db,
            "npc_dota_hero_dawnbreaker",
            &sess_d.selected_archetype_id,
            &dz_bag,
            &starred_set,
            rew,
        );
    }
    println!("=== [4/4] Dawnbreaker 4K Grand Finale Doozy (4424g, Echo Sabre in bag) ===");
    println!("  reward={:?}", res_dz.reward);
    let dz_rew = res_dz
        .reward
        .as_ref()
        .ok_or_else(|| "Dawnbreaker Doozy 4K FAILED: reward was None!".to_string())?;
    let charge_idx = dz_rew
        .cards
        .iter()
        .position(|c| c.id == "charge")
        .ok_or_else(|| format!("Dawnbreaker Doozy 4K FAILED: Card 1 (+1 物品充能强化) missed! cards={:?}", dz_rew.cards))?;
    if dz_rew.pick_idx != Some(charge_idx) {
        return Err(format!(
            "Dawnbreaker Doozy 4K FAILED: expected pick_idx=Some({charge_idx}) for Echo Sabre charge synergy, got {:?} (skip={})",
            dz_rew.pick_idx, dz_rew.skip
        ));
    }
    if !matches!(
        &dz_rew.cards[charge_idx].reason,
        dbt::core::midway::mom_engine::RewardReasonTag::PassiveChargeFor { item_id }
            if item_id == "item_echo_sabre"
    ) {
        return Err(format!(
            "Dawnbreaker Doozy 4K FAILED: charge card reason missing item_echo_sabre: {:?}",
            dz_rew.cards[charge_idx]
        ));
    }
    if let Some(amp) = dz_rew.cards.iter().find(|c| c.id == "amplifier") {
        let amp_reason_zh =
            dbt::core::i18n::format_reward_reason(Language::ZhCn, &amp.reason);
        if amp_reason_zh.chars().any(|ch| ch.is_ascii_alphabetic()) {
            return Err(format!(
                "Dawnbreaker Doozy 4K FAILED: amplifier card leaked English text: {:?}",
                amp
            ));
        }
        if amp.win_delta <= 0.0 {
            return Err(format!(
                "Dawnbreaker Doozy 4K FAILED: affordable pure-positive amplifier scored <= 0: {:?}",
                amp
            ));
        }
    } else {
        return Err(format!("Dawnbreaker Doozy 4K FAILED: missing amplifier card! cards={:?}", dz_rew.cards));
    }
    if let Some(leave_idx) = dz_rew.cards.iter().position(|c| c.id == "leave") {
        if dz_rew.pick_idx == Some(leave_idx) {
            return Err("Dawnbreaker Doozy 4K FAILED: Leave card was highlighted as winner!".to_string());
        }
    }
    let scene_dz = build_mom_overlay_scene_full(
        &res_dz,
        &db,
        &sess_d.board,
        &dz_bag,
        4424,
        true,
        0,
        None,
        14,
        7,
        &[],
        Some(3),
    );
    let panel4_full = render_overlay_1080(&img_dz, &scene_dz)?;
    let panel4 = image::imageops::crop_imm(&panel4_full, 280, 220, 1280, 640).to_image();

    // Assemble 2×2 grid: tile_w = 840, tile_h = 540 -> total 1716 × 1168 (<= 1800px wide!)
    let tile_w = 840u32;
    let tile_h = 540u32;
    let pad = 12u32;
    let hdr_h = 26u32;
    let grid_w = tile_w * 2 + pad * 3; // 1716 <= 1800
    let grid_h = (tile_h + hdr_h) * 2 + pad * 3; // 1168
    let mut grid = Canvas::new(grid_w, grid_h, C_BG_OUTER)?;

    let place_tile = |grid: &mut Canvas, col: u32, row: u32, title: &str, img: &RgbaImage| {
        let ox = (pad + col * (tile_w + pad)) as i32;
        let oy = (pad + row * (tile_h + hdr_h + pad)) as i32;
        grid.draw_text_clipped(title, ox, oy + 4, tile_w as i32, 12.5, C_BRONZE);
        let resized = DynamicImage::ImageRgba8(img.clone())
            .resize_exact(tile_w, tile_h, FilterType::Lanczos3)
            .to_rgba8();
        grid.blit_rgba(&resized, ox, oy + hdr_h as i32, tile_w, tile_h);
        grid.stroke_rect(ox, oy + hdr_h as i32, tile_w as i32, tile_h as i32, 1, C_BRONZE_DIM);
    };

    place_tile(
        &mut grid,
        0,
        0,
        "1. 剧毒 4K (205g) · 右侧2400g传说已锁 + 留给秘术师铠甲 (不遮挡价格)",
        &panel1,
    );
    place_tile(
        &mut grid,
        1,
        0,
        "2. 破晓辰星 1-2 (678g) · 纯攒钱空商店胶囊 (本轮无目标 · 建议攒钱)",
        &panel2,
    );
    place_tile(
        &mut grid,
        0,
        1,
        "3. 破晓辰星 2-3 (1750g) · 右上已购压暗零高亮 + 底部阴影攻击之爪仍高亮",
        &panel3,
    );
    place_tile(
        &mut grid,
        1,
        1,
        "4. 破晓辰星盛大终场 超绝蛙 (4424g) · 充能命中回音战刃 / 增幅纯中文 / 离开零高亮",
        &panel4,
    );

    grid.img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.3.2 4-panel verification grid: {} ({}x{})",
        out_path.display(),
        grid_w,
        grid_h
    );
    Ok(())
}

/// Render the v0.3.3 unified hover & cursor visual audit grid (`1444 × 940`, <= 1800px wide).
/// Mirrors the exact RGB tokens in `src/platform/ui_chrome.rs::theme` & `resolve_interactive_style`.
pub fn cmd_render_hover_audit(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::i18n::{archetype_name, hero_name, Language};
    use dbt::core::midway::search_midway_heroes;
    use dbt::core::model::AppMode;
    use dbt::core::ui_nav::{
        AboutModalLayout, CollapsedStripLayout, HoverTone, SettingsPopoverLayout, TopBarLayout,
    };

    let out_path = args
        .first()
        .map(PathBuf::from)
        .or_else(|| std::env::var("FULCRUM_HOVER_AUDIT_OUT").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("target/verify/hover_audit_grid.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let db_bytes = std::fs::read(repo_root.join("assets/midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&db_bytes)?;
    let meta_bytes = std::fs::read(repo_root.join("assets/meta_matrix.json"))
        .map_err(|e| format!("read meta_matrix.json: {e}"))?;
    let meta: dbt::core::model::MetaMatrix =
        serde_json::from_slice(&meta_bytes).map_err(|e| format!("parse meta_matrix: {e}"))?;
    let hero_db = HeroDb::from_matrix(meta);

    let hero_atlas_bytes = std::fs::read(repo_root.join("assets/hero_portraits.bin"))
        .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
    let hero_atlas = PortraitAtlas::parse(&hero_atlas_bytes)?;
    let item_atlas_bytes = std::fs::read(repo_root.join("assets/midway_items.bin"))
        .map_err(|e| format!("read midway_items.bin: {e}"))?;
    let item_atlas = PortraitAtlas::parse(&item_atlas_bytes)?;
    let brand_icon = std::fs::read(repo_root.join("assets/icon.png"))
        .ok()
        .and_then(|b| image::load_from_memory(&b).ok())
        .map(|im| im.to_rgba8());

    // Exact 1:1 mirror of `ui_chrome::theme` unified hover tokens
    const H_STD_BG: Rgba<u8> = Rgba([39, 45, 58, 255]);
    const H_STD_BDR: Rgba<u8> = Rgba([170, 142, 90, 255]);
    const H_STD_FG: Rgba<u8> = Rgba([232, 226, 212, 255]);

    const H_ACT_BG: Rgba<u8> = Rgba([56, 46, 29, 255]);
    const H_ACT_BDR: Rgba<u8> = Rgba([232, 197, 116, 255]);
    const H_ACT_FG: Rgba<u8> = Rgba([246, 226, 168, 255]);

    const H_DNG_BG: Rgba<u8> = Rgba([88, 28, 30, 255]);
    const H_DNG_BDR: Rgba<u8> = Rgba([218, 86, 80, 255]);
    const H_DNG_FG: Rgba<u8> = Rgba([255, 255, 255, 255]);

    const H_ROW_BG: Rgba<u8> = Rgba([36, 42, 54, 255]);
    const H_ROW_BDR: Rgba<u8> = Rgba([178, 148, 92, 255]);
    const H_ROW_FG: Rgba<u8> = Rgba([232, 226, 212, 255]);

    const C_ASH: Rgba<u8> = Rgba([158, 152, 140, 255]);
    const C_AGH_BG: Rgba<u8> = Rgba([26, 38, 56, 255]);
    const C_AGH_BDR: Rgba<u8> = Rgba([124, 178, 228, 255]);
    const C_AGH_FG: Rgba<u8> = Rgba([176, 214, 248, 255]);
    const C_AGH_HOV_BG: Rgba<u8> = Rgba([45, 57, 75, 255]);
    const C_AGH_HOV_BDR: Rgba<u8> = Rgba([160, 214, 255, 255]);
    const C_AGH_HOV_FG: Rgba<u8> = Rgba([199, 237, 255, 255]);

    let resolve_box = |tone: HoverTone, active: bool, is_hov: bool| -> (Rgba<u8>, Rgba<u8>, Rgba<u8>) {
        match tone {
            HoverTone::Danger => {
                if is_hov {
                    (H_DNG_BG, H_DNG_BDR, H_DNG_FG)
                } else {
                    (C_SLATE_2, C_BRONZE_DARK, C_ASH)
                }
            }
            HoverTone::Active => {
                if is_hov {
                    (H_ACT_BG, H_ACT_BDR, H_ACT_FG)
                } else {
                    (C_BRONZE_WELL, C_BRONZE, C_BRONZE)
                }
            }
            HoverTone::Standard => {
                if active {
                    if is_hov {
                        (H_ACT_BG, H_ACT_BDR, H_ACT_FG)
                    } else {
                        (C_BRONZE_WELL, C_BRONZE, C_BRONZE)
                    }
                } else if is_hov {
                    (H_STD_BG, H_STD_BDR, H_STD_FG)
                } else {
                    (C_SLATE_2, C_BRONZE_DARK, C_ASH)
                }
            }
            HoverTone::CardRow => {
                if active {
                    if is_hov {
                        (H_ACT_BG, H_ACT_BDR, H_ACT_FG)
                    } else {
                        (C_BRONZE_WELL, C_BRONZE, C_BRONZE)
                    }
                } else if is_hov {
                    (H_ROW_BG, H_ROW_BDR, H_ROW_FG)
                } else {
                    (C_SLATE_1, C_BRONZE_DARK, C_IVORY)
                }
            }
            HoverTone::Accent => {
                if is_hov {
                    (C_AGH_HOV_BG, C_AGH_HOV_BDR, C_AGH_HOV_FG)
                } else {
                    (C_AGH_BG, C_AGH_BDR, C_AGH_FG)
                }
            }
            HoverTone::Scrollbar => (C_BRONZE, C_BRONZE, C_IVORY),
        }
    };

    let draw_hover_chip = |cv: &mut Canvas,
                           x: i32,
                           y: i32,
                           w: i32,
                           h: i32,
                           lbl: &str,
                           tone: HoverTone,
                           active: bool,
                           is_hov: bool| {
        let (bg, bdr, fg) = resolve_box(tone, active, is_hov);
        cv.fill_rect(x, y, w, h, bg);
        cv.stroke_rect(x, y, w, h, 1, bdr);
        cv.draw_text_centered(lbl, x, y, w, h, 9.2, fg);
        if is_hov {
            // Subtle bright gold hand-cursor beacon at bottom-right corner
            cv.fill_rect(x + w - 4, y + h - 4, 3, 3, H_ACT_BDR);
        }
    };

    let draw_panel_frame = |cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str| {
        cv.draw_text_clipped(title, x, y - 20, w, 11.5, C_BRONZE);
        cv.fill_rect(x, y, w, h, C_BG_OBSIDIAN);
        cv.stroke_rect(x, y, w, h, 1, C_BRONZE_DIM);
    };

    let draw_top_bar_demo = |cv: &mut Canvas,
                             ox: i32,
                             oy: i32,
                             hov_mode_mw: bool,
                             hov_ct: bool,
                             hov_pin: bool,
                             hov_gear: bool,
                             hov_close: bool| {
        let lang = Language::ZhCn;
        let tb = TopBarLayout::expanded_for_lang(AppMode::Midway, false, lang);
        cv.fill_rect(ox, oy, 460, 36, C_SLATE_1);
        cv.fill_rect(ox + 8, oy, 444, 2, C_BRONZE);
        cv.stroke_rect(ox, oy, 460, 36, 1, C_BRONZE_DARK);
        if let Some(ref ic) = brand_icon {
            cv.blit_rgba(ic, ox + 12, oy + 9, 18, 18);
        }
        cv.draw_text_clipped("DBT", ox + 36, oy + 11, 68, 11.5, C_IVORY);
        if let Some(sr) = tb.sync_rect {
            cv.fill_rect(ox + sr.left as i32, oy + sr.top as i32, sr.width() as i32, 20, C_SLATE_2);
            cv.stroke_rect(ox + sr.left as i32, oy + sr.top as i32, sr.width() as i32, 20, 1, C_BRONZE_DARK);
            cv.draw_text_clipped("迷乱同步", ox + sr.left as i32 + 12, oy + 13, 86, 9.2, C_WIN_POS);
        }
        if let Some(amr) = tb.btn_app_mode {
            let x = ox + amr.left as i32;
            let y = oy + amr.top as i32;
            let hw = (amr.width() * 0.5) as i32;
            let h = amr.height() as i32;
            draw_hover_chip(cv, x, y, hw, h, "BP", HoverTone::Standard, false, false);
            draw_hover_chip(cv, x + hw, y, hw, h, "迷乱", HoverTone::Active, true, hov_mode_mw);
        }
        if let Some(ctr) = tb.btn_click_through {
            draw_hover_chip(cv, ox + ctr.left as i32, oy + ctr.top as i32, ctr.width() as i32, ctr.height() as i32, "穿透", HoverTone::Standard, false, hov_ct);
        }
        if let Some(pr) = tb.btn_pin {
            draw_hover_chip(cv, ox + pr.left as i32, oy + pr.top as i32, pr.width() as i32, pr.height() as i32, "置顶", HoverTone::Active, true, hov_pin);
        }
        if let Some(gr) = tb.btn_settings {
            let (bg, bdr, fg) = resolve_box(HoverTone::Standard, false, hov_gear);
            let gx = ox + gr.left as i32;
            let gy = oy + gr.top as i32;
            let gw = gr.width() as i32;
            let gh = gr.height() as i32;
            cv.fill_rect(gx, gy, gw, gh, bg);
            cv.stroke_rect(gx, gy, gw, gh, 1, bdr);
            cv.stroke_circle((gx + gw / 2) as f32, (gy + gh / 2) as f32, 4.0, 1.4, fg);
        }
        draw_hover_chip(cv, ox + tb.btn_collapse.left as i32, oy + tb.btn_collapse.top as i32, tb.btn_collapse.width() as i32, tb.btn_collapse.height() as i32, "—", HoverTone::Standard, false, false);
        if let Some(cr) = tb.btn_close {
            draw_hover_chip(cv, ox + cr.left as i32, oy + cr.top as i32, cr.width() as i32, cr.height() as i32, "×", HoverTone::Danger, false, hov_close);
        }
    };

    // 3 columns × 2 rows (`1460 × 860`, <= 1800px wide)
    let pw = 468i32;
    let ph = 390i32;
    let gap = 16i32;
    let w = (pw * 3 + gap * 4) as u32;
    let h = (ph * 2 + gap * 3 + 52) as u32;
    let mut cv = Canvas::new(w, h, C_BG_OUTER)?;

    // Global banner
    cv.draw_text_clipped(
        "Fulcrum v0.3.3 全界面统一 Hover & 光标 (IDC_HAND) 视觉验收矩阵 · 零散写 / 零残影 / 穿透锁死铁律",
        gap,
        10,
        (w as i32) - gap * 2,
        13.0,
        H_ACT_BDR,
    );

    let p_xy = |col: i32, row: i32| -> (i32, i32) {
        (gap + col * (pw + gap), 56 + row * (ph + gap + 22))
    };

    // ── Panel 1: Top Bar Hover (Standard / Active / Danger ×) + Token Legend ──
    {
        let (x, y) = p_xy(0, 0);
        draw_panel_frame(&mut cv, x, y, pw, ph, "1. 顶栏统一 Hover：普通 / 激活保留金底 / 关闭 × 危险暗红");
        cv.draw_text_clipped("A) 普通按钮 Hover ([穿透] 提亮底 + 暖金亮边 + 象牙字)", x + 8, y + 10, 452, 9.5, C_ASH);
        draw_top_bar_demo(&mut cv, x + 4, y + 26, false, true, false, false, false);

        cv.draw_text_clipped("B) 激活按钮 Hover ([迷乱] & [置顶] 保留金底微提亮，不覆盖成灰底!)", x + 8, y + 74, 452, 9.5, H_ACT_BDR);
        draw_top_bar_demo(&mut cv, x + 4, y + 90, true, false, true, false, false);

        cv.draw_text_clipped("C) 关闭按钮 Hover ([×] 危险暗红底 + 亮红边 + 纯白叉号)", x + 8, y + 138, 452, 9.5, H_DNG_BDR);
        draw_top_bar_demo(&mut cv, x + 4, y + 154, false, false, false, false, true);

        cv.draw_text_clipped("D) 统一 HoverTone 视觉规范色卡 (ui_chrome::theme 单源真值)", x + 8, y + 206, 452, 10.0, C_BRONZE);
        let swatches: [(&str, HoverTone, bool); 5] = [
            ("Standard 普通态", HoverTone::Standard, false),
            ("Active 激活/星标态", HoverTone::Active, true),
            ("Danger 关闭 × 态", HoverTone::Danger, false),
            ("CardRow 列表行/卡片", HoverTone::CardRow, false),
            ("Accent 阿哈/古董态", HoverTone::Accent, true),
        ];
        for (i, (label, tone, act)) in swatches.iter().enumerate() {
            let sy = y + 226 + (i as i32) * 30;
            draw_hover_chip(&mut cv, x + 10, sy, 146, 22, "Idle 常态", *tone, *act, false);
            cv.draw_text_centered("→", x + 158, sy, 18, 22, 11.0, C_BRONZE);
            draw_hover_chip(&mut cv, x + 178, sy, 150, 22, "Hover 悬停态", *tone, *act, true);
            cv.draw_text_clipped(label, x + 336, sy + 5, 126, 9.2, C_IVORY);
        }
    }

    // ── Panel 2: Collapsed Strip (`184×32` & Mode 2 `280×84`) + Click-Through Lock ──
    {
        let (x, y) = p_xy(1, 0);
        draw_panel_frame(&mut cv, x, y, pw, ph, "2. 收起态窄条 & 穿透铁律 (穿透时仅[穿透]可点/Hover)");
        let s_std = CollapsedStripLayout::standard();

        // A) Normal collapsed strip, hovering [展开]
        cv.draw_text_clipped("A) 未开穿透 · 悬停 [展开] (标准亮边 + 手型光标)", x + 12, y + 14, 444, 9.5, C_ASH);
        let sx1 = x + 12;
        let sy1 = y + 34;
        cv.fill_rect(sx1, sy1, 184, 32, C_BG_OBSIDIAN);
        cv.stroke_rect(sx1, sy1, 184, 32, 1, C_BRONZE);
        if let Some(ref ic) = brand_icon {
            cv.blit_rgba(ic, sx1 + 8, sy1 + 8, 16, 16);
        }
        cv.draw_text_clipped("DBT", sx1 + 28, sy1 + 10, 66, 10.2, C_IVORY);
        draw_hover_chip(&mut cv, sx1 + s_std.btn_click_through.left as i32, sy1 + 6, 36, 20, "穿透", HoverTone::Standard, false, false);
        draw_hover_chip(&mut cv, sx1 + s_std.btn_expand.left as i32, sy1 + 6, 38, 20, "展开", HoverTone::Standard, false, true);

        // B) Click-through ON, hovering floating [穿透], [展开] strictly locked 0-hover
        cv.draw_text_clipped("B) 穿透开启 · 仅浮动 [穿透] 激活态 Hover，[展开] 100% 穿透无 Hover!", x + 12, y + 86, 444, 9.5, H_ACT_BDR);
        let sy2 = y + 106;
        cv.fill_rect(sx1, sy2, 184, 32, C_BG_OBSIDIAN);
        cv.stroke_rect(sx1, sy2, 184, 32, 1, C_BRONZE);
        if let Some(ref ic) = brand_icon {
            cv.blit_rgba(ic, sx1 + 8, sy2 + 8, 16, 16);
        }
        cv.draw_text_clipped("DBT", sx1 + 28, sy2 + 10, 66, 10.2, C_IVORY);
        draw_hover_chip(&mut cv, sx1 + s_std.btn_click_through.left as i32, sy2 + 6, 36, 20, "穿透", HoverTone::Active, true, true);
        draw_hover_chip(&mut cv, sx1 + s_std.btn_expand.left as i32, sy2 + 6, 38, 20, "展开", HoverTone::Standard, false, false);
        cv.draw_text_clipped("← [展开] 穿透锁死：无 Hover / 无手型光标", sx1 + 194, sy2 + 10, 250, 9.2, C_ASH);

        // C) Mode 2 Combat Guide Strip (`280×84`), Click-Through ON
        cv.draw_text_clipped("C) 迷乱战斗收起条 (280×84) · 穿透开启仅 [穿透] Hover", x + 12, y + 162, 444, 9.5, C_ASH);
        let guide = "核心围绕大招爆发清场，补出冷却缩减后无限连招收割全场。";
        let s_m2 = CollapsedStripLayout::midway_with_guide(guide);
        let sy3 = y + 182;
        cv.fill_rect(sx1, sy3, s_m2.width as i32, s_m2.height as i32, C_BG_OBSIDIAN);
        cv.stroke_rect(sx1, sy3, s_m2.width as i32, s_m2.height as i32, 1, C_BRONZE);
        if let Some(ref ic) = brand_icon {
            cv.blit_rgba(ic, sx1 + 8, sy3 + 8, 16, 16);
        }
        cv.draw_text_clipped("狙击手 · 物理爆头", sx1 + 28, sy3 + 10, 158, 10.0, C_IVORY);
        draw_hover_chip(&mut cv, sx1 + s_m2.btn_click_through.left as i32, sy3 + 6, 36, 20, "穿透", HoverTone::Active, true, true);
        draw_hover_chip(&mut cv, sx1 + s_m2.btn_expand.left as i32, sy3 + 6, 38, 20, "展开", HoverTone::Standard, false, false);
        cv.fill_rect(sx1 + 10, sy3 + 36, 260, 44, C_SLATE_1);
        cv.fill_rect(sx1 + 10, sy3 + 38, 2, 40, C_BRONZE);
        cv.draw_wrapped_text(guide, sx1 + 18, sy3 + 40, 246, 10.2, 14, 3, C_IVORY);

        // D) Floating ct_btn_hwnd enlarged comparison
        cv.draw_text_clipped("D) 独立浮动 [穿透] 窗口 (ct_btn_hwnd) 常态 vs Hover", x + 12, y + 290, 444, 9.5, C_BRONZE);
        draw_hover_chip(&mut cv, sx1, y + 314, 72, 26, "穿透 (常态)", HoverTone::Active, true, false);
        cv.draw_text_centered("→", sx1 + 76, y + 314, 20, 26, 12.0, C_BRONZE);
        draw_hover_chip(&mut cv, sx1 + 100, y + 314, 84, 26, "穿透 (Hover)", HoverTone::Active, true, true);
        cv.draw_text_clipped("保留暖金识别度 + 亮金边", sx1 + 194, y + 321, 220, 9.5, H_ACT_FG);
    }

    // ── Panel 3: Settings Popover (`248×356`) Unified Hover ──
    {
        let (x, y) = p_xy(2, 0);
        draw_panel_frame(&mut cv, x, y, pw, ph, "3. 设置弹窗全项 Hover：选中项 / 普通项 / 底部操作行亮边");
        let pop = SettingsPopoverLayout::anchored();
        let ox = x + 18 - pop.bounds.left as i32;
        let oy = y + 16 - pop.bounds.top as i32;
        let px0 = ox + pop.bounds.left as i32;
        let py0 = oy + pop.bounds.top as i32;
        cv.fill_rect(px0, py0, pop.bounds.width() as i32, pop.bounds.height() as i32, C_BG_OBSIDIAN);
        cv.stroke_rect(px0, py0, pop.bounds.width() as i32, pop.bounds.height() as i32, 1, C_BRONZE);

        cv.draw_text_clipped("透明度", px0 + 12, py0 + 16, 66, 9.5, C_ASH);
        draw_hover_chip(&mut cv, ox + pop.btn_opacity_standard.left as i32, oy + pop.btn_opacity_standard.top as i32, 46, 22, "标准", HoverTone::Active, true, true);
        draw_hover_chip(&mut cv, ox + pop.btn_opacity_light.left as i32, oy + pop.btn_opacity_light.top as i32, 46, 22, "轻透", HoverTone::Standard, false, false);
        draw_hover_chip(&mut cv, ox + pop.btn_opacity_translucent.left as i32, oy + pop.btn_opacity_translucent.top as i32, 46, 22, "半透", HoverTone::Standard, false, false);

        cv.draw_text_clipped("语言", px0 + 12, py0 + 40, 120, 9.5, C_ASH);
        draw_hover_chip(&mut cv, ox + pop.btn_lang_auto.left as i32, oy + pop.btn_lang_auto.top as i32, 224, 21, "跟随系统", HoverTone::Active, true, false);
        for (idx, &l) in Language::DISPLAY_ORDER.iter().enumerate() {
            let r = pop.btn_langs[idx];
            let is_hov = idx == 0; // Highlight English cell to show Standard Hover
            draw_hover_chip(&mut cv, ox + r.left as i32, oy + r.top as i32, r.width() as i32, r.height() as i32, l.native_label(), HoverTone::Standard, false, is_hov);
        }

        let draw_set_row = |cv: &mut Canvas, r: dbt::core::ui_nav::NavRect, lbl: &str, is_hov: bool| {
            let (bg, bdr, fg) = resolve_box(HoverTone::CardRow, false, is_hov);
            let rx = ox + r.left as i32;
            let ry = oy + r.top as i32;
            let rw = r.width() as i32;
            let rh = r.height() as i32;
            cv.fill_rect(rx, ry, rw, rh, bg);
            cv.stroke_rect(rx, ry, rw, rh, 1, bdr);
            cv.draw_text_clipped(lbl, rx + 8, ry + 6, rw - 16, 9.6, fg);
        };
        draw_set_row(&mut cv, pop.btn_combat_auto_collapse, "战斗自动收起", false);
        draw_set_row(&mut cv, pop.btn_reset_panel, "重置当前面板", true);
        draw_set_row(&mut cv, pop.btn_refresh_meta, "刷新排位高分局数据", false);
        draw_set_row(&mut cv, pop.btn_check_update, "检查更新", false);
        draw_set_row(&mut cv, pop.btn_about, "关于 Fulcrum", true);

        // Callout annotations on right side of panel
        let ax = px0 + 258;
        cv.draw_text_clipped("← 选中项 Hover:\n   保留金底 + 亮金边", ax, py0 + 10, 186, 9.2, H_ACT_BDR);
        cv.draw_text_clipped("← 未选语种 Hover:\n   统一亮边 + 象牙字", ax, py0 + 80, 186, 9.2, H_STD_BDR);
        cv.draw_text_clipped("← 底部操作行 Hover:\n   统一提亮底 + 清晰亮边\n   (不再只改灰底不亮边!)", ax, py0 + 230, 186, 9.2, H_ROW_BDR);
        cv.draw_text_clipped("← 关于弹窗入口 Hover:\n   同套 CardRow 规范", ax, py0 + 318, 186, 9.2, H_ROW_BDR);
    }

    // ── Panel 4: 6-Slot Kit Card & Archetype Capsules + Switch Hint ──
    {
        let (x, y) = p_xy(0, 1);
        draw_panel_frame(&mut cv, x, y, pw, ph, "4. 六件套星标格 / 流派胶囊 / 转流派条 / 其他折叠条 Hover");

        let hero_npc = "npc_dota_hero_sniper";
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, hero_npc);
        sess.mark_rubick_stage1_seen(&db);
        if let Some(_first_kit) = sess.board.kits.first().map(|k| k.kit.items.clone()) {
            sess.select_kit(&db, 0);
        }

        // Archetype capsules (showing normal + active hover + Aghanim Accent hover)
        cv.draw_text_clipped("A) 流派胶囊：普通 / 激活态 Hover / 阿哈利姆蓝金 Accent Hover", x + 12, y + 12, 444, 9.5, C_ASH);
        let ay = y + 30;
        let caps = &sess.visible_archetypes;
        for (i, c) in caps.iter().take(3).enumerate() {
            let cx = x + 12 + (i as i32) * 148;
            let lbl = format!("{} {}", archetype_name(Language::ZhCn, &c.id, &c.name_zh), format_share_int(c.clear_share));
            let tone = if c.is_aghanim {
                HoverTone::Accent
            } else if i == 0 {
                HoverTone::Active
            } else {
                HoverTone::Standard
            };
            draw_hover_chip(&mut cv, cx, ay, 144, 22, &lbl, tone, i == 0 || c.is_aghanim, i == 0 || c.is_aghanim);
        }

        // Switch hint bar: accept CardRow hover + dismiss Danger hover
        cv.draw_text_clipped("B) 转流派条 Hover + 关闭 × 危险暗红 Hover", x + 12, y + 66, 444, 9.5, C_ASH);
        let by = y + 84;
        let (bg, bdr, _) = resolve_box(HoverTone::CardRow, false, true);
        cv.fill_rect(x + 12, by, 444, 22, bg);
        cv.stroke_rect(x + 12, by, 444, 22, 1, bdr);
        cv.draw_text_clipped("可转 物理暴击 68.4%", x + 20, by + 5, 380, 9.8, H_ACT_FG);
        draw_hover_chip(&mut cv, x + 434, by + 1, 21, 20, "×", HoverTone::Danger, false, true);

        // 6-Slot Kit Card
        cv.draw_text_clipped("C) 六件套：[★ 全套] 激活 Hover + 6 单件星标格 (星标/普通 Hover)", x + 12, y + 120, 444, 9.5, C_ASH);
        if let Some(kit) = sess.board.kits.first() {
            let ky = y + 138;
            cv.fill_rect(x + 12, ky, 444, 62, C_BRONZE_WELL);
            cv.stroke_rect(x + 12, ky, 444, 62, 1, C_BRONZE);
            cv.draw_text_clipped(
                &format!(
                    "#1  {}",
                    format_kit_clear_share(kit.kit.pick_pct, kit.kit.sample_n),
                ),
                x + 20,
                ky + 6,
                300,
                10.5,
                C_IVORY,
            );
            draw_hover_chip(&mut cv, x + 368, ky + 4, 58, 18, "★ 全套", HoverTone::Active, true, true);
            draw_hover_chip(&mut cv, x + 430, ky + 4, 20, 18, "▾", HoverTone::Standard, false, false);

            for (si, slot) in kit.slots.iter().take(6).enumerate() {
                let sx = x + 20 + (si as i32) * 71;
                let sy = ky + 28;
                let is_starred = si < 3; // show first 3 starred, last 3 unstarred for clear comparison
                let is_hov = si == 1 || si == 4; // hover #2 (starred Active) and #5 (unstarred Standard)
                let (sbg, sbdr, sfg) = resolve_box(
                    if is_starred { HoverTone::Active } else { HoverTone::Standard },
                    is_starred,
                    is_hov,
                );
                cv.fill_rect(sx, sy, 67, 26, sbg);
                cv.stroke_rect(sx, sy, 67, 26, 1, sbdr);
                if let Some(ic) = decode_atlas_image(&item_atlas, slot.icon_id) {
                    cv.blit_rgba(&ic, sx + 2, sy + 1, 34, 24);
                }
                cv.draw_text_centered(if is_starred { "★" } else { "☆" }, sx + 38, sy, 26, 26, 11.5, sfg);
            }
            cv.draw_text_clipped("↑ 格2: 已星标 Hover(金底提亮+亮金边)    ↑ 格5: 未星标 Hover(提亮+暖金边)", x + 16, ky + 66, 440, 9.0, H_ACT_BDR);
        }

        // Collapsible Other fold bar hover
        cv.draw_text_clipped("D) 折叠条 (`其他`) & 5 分类胶囊 Hover", x + 12, y + 232, 444, 9.5, C_ASH);
        let oy = y + 250;
        let (obg, obdr, _) = resolve_box(HoverTone::CardRow, false, true);
        cv.fill_rect(x + 12, oy, 444, 26, obg);
        cv.stroke_rect(x + 12, oy, 444, 26, 1, obdr);
        cv.draw_text_clipped("▾ 其他 (148)", x + 20, oy + 7, 200, 10.0, H_ACT_FG);

        let cats = ["物理", "法系", "前排", "辅助", "功能"];
        for (i, &c) in cats.iter().enumerate() {
            let cx = x + 12 + (i as i32) * 89;
            draw_hover_chip(&mut cv, cx, oy + 32, 87, 22, c, if i == 0 { HoverTone::Active } else { HoverTone::Standard }, i == 0, i == 0 || i == 2);
        }

        // 2-col transition item card hover
        let ty = oy + 62;
        let (cbg, cbdr, _) = resolve_box(HoverTone::CardRow, false, true);
        cv.fill_rect(x + 12, ty, 214, 42, cbg);
        cv.stroke_rect(x + 12, ty, 214, 42, 1, cbdr);
        cv.draw_text_clipped("过渡装卡片 Hover (亮边)", x + 20, ty + 14, 170, 9.5, C_IVORY);
        draw_hover_chip(&mut cv, x + 202, ty + 4, 20, 20, "☆", HoverTone::Standard, false, true);

        let (sbg, sbdr, _) = resolve_box(HoverTone::Active, true, true);
        cv.fill_rect(x + 236, ty, 220, 42, sbg);
        cv.stroke_rect(x + 236, ty, 220, 42, 1, sbdr);
        cv.draw_text_clipped("已星标卡片 Hover (保金底)", x + 244, ty + 14, 172, 9.5, H_ACT_FG);
        draw_hover_chip(&mut cv, x + 432, ty + 4, 20, 20, "★", HoverTone::Active, true, true);
    }

    // ── Panel 5: 31-Hero Visual Picker Popover Hover ──
    {
        let (x, y) = p_xy(1, 1);
        draw_panel_frame(&mut cv, x, y, pw, ph, "5. 英雄选择弹窗 Hover：当前英雄 Active Hover vs 普通格 CardRow Hover");

        let heroes = search_midway_heroes(&db, "");
        let cols = 6usize;
        let cell_w = 70i32;
        let cell_h = 48i32;
        let cgap = 4i32;
        let gx0 = x + 14;
        let gy0 = y + 40;

        // Search box
        cv.fill_rect(gx0, y + 10, 440, 22, C_SLATE_1);
        cv.stroke_rect(gx0, y + 10, 440, 22, 1, C_BRONZE_DIM);
        cv.draw_text_clipped("搜英雄 (点击任意英雄格显示手型光标 IDC_HAND)", gx0 + 8, y + 15, 420, 9.5, C_ASH);

        for (idx, h) in heroes.iter().take(30).enumerate() {
            let col = (idx % cols) as i32;
            let row = (idx / cols) as i32;
            let cx = gx0 + col * (cell_w + cgap);
            let cy = gy0 + row * (cell_h + cgap);
            let is_cur = idx == 0;
            let is_hov = idx == 0 || idx == 7; // Current hero Active Hover + Normal cell CardRow Hover
            let (bg, bdr, fg) = resolve_box(
                if is_cur { HoverTone::Active } else { HoverTone::CardRow },
                is_cur,
                is_hov,
            );
            cv.fill_rect(cx, cy, cell_w, cell_h, bg);
            cv.stroke_rect(cx, cy, cell_w, cell_h, 1, bdr);
            if let Some(hid) = hero_db.hero_id_by_npc(&h.npc) {
                if let Some(port) = decode_atlas_image(&hero_atlas, hid) {
                    cv.blit_rgba(&port, cx + 11, cy + 3, 48, 27);
                }
            }
            let hname = hero_name(Language::ZhCn, &h.npc, &h.zh, &h.en);
            let sn = truncate_chars(&hname, 5);
            cv.draw_text_centered(&sn, cx + 2, cy + 32, cell_w - 4, 14, 8.8, fg);
        }
        cv.draw_text_clipped("格1: 当前英雄 Active Hover (保金底+亮金边)  |  格8: 普通英雄 CardRow Hover (提亮+亮边)", x + 14, y + 308, 440, 9.2, H_ACT_BDR);
    }

    // ── Panel 6: About Modal & Mode 1 BP Window Controls Hover ──
    {
        let (x, y) = p_xy(2, 1);
        draw_panel_frame(&mut cv, x, y, pw, ph, "6. 关于弹窗 (× / GitHub行 / 更新钮) & Window 1 BP 控件 Hover");
        let about = AboutModalLayout::centered();
        let ax = x + 16;
        let ay = y + 14;
        let aw = 436i32;

        // Compact About card showcase
        cv.fill_rect(ax, ay, aw, 152, C_SLATE_1);
        cv.stroke_rect(ax, ay, aw, 152, 1, C_BRONZE);
        cv.draw_text_clipped("Fulcrum  v0.3.3", ax + 14, ay + 12, 200, 12.0, C_IVORY);
        draw_hover_chip(&mut cv, ax + aw - 34, ay + 10, 22, 22, "×", HoverTone::Danger, false, true);

        let (rbg, rbdr, _) = resolve_box(HoverTone::CardRow, false, true);
        cv.fill_rect(ax + 14, ay + 48, aw - 28, 24, rbg);
        cv.stroke_rect(ax + 14, ay + 48, aw - 28, 24, 1, rbdr);
        cv.draw_text_clipped("GitHub", ax + 22, ay + 54, 80, 9.6, C_IVORY);
        cv.draw_text_right("rinchan-hoshino/fulcrum ↗", ax + aw - 22, ay + 54, 9.6, H_ACT_FG);

        draw_hover_chip(&mut cv, ax + 14, ay + 84, aw - 28, 26, "检查更新 (Hover)", HoverTone::Standard, false, true);
        cv.draw_text_clipped("关于弹窗：关闭 × 暗红 / GitHub 行亮边 / 按钮统一亮边", ax + 14, ay + 122, aw - 28, 9.2, C_ASH);

        // Mode 1 BP controls showcase
        let by = y + 186;
        cv.draw_text_clipped("Window 1 (BP 模式) 统一 Hover：AP|CM / 位置筛选 / ★常用 / 推荐行 & 星标", ax, by, aw, 9.5, C_BRONZE);
        draw_hover_chip(&mut cv, ax, by + 22, 34, 22, "AP", HoverTone::Active, true, true);
        draw_hover_chip(&mut cv, ax + 34, by + 22, 34, 22, "CM", HoverTone::Standard, false, false);
        draw_hover_chip(&mut cv, ax + 78, by + 22, 42, 22, "自动", HoverTone::Active, true, true);
        draw_hover_chip(&mut cv, ax + 124, by + 22, 26, 22, "1", HoverTone::Standard, false, true);
        draw_hover_chip(&mut cv, ax + 154, by + 22, 26, 22, "2", HoverTone::Standard, false, false);
        draw_hover_chip(&mut cv, ax + 190, by + 22, 64, 22, "★ 常用", HoverTone::Active, true, true);
        draw_hover_chip(&mut cv, ax + 264, by + 22, 62, 22, "刷新数据", HoverTone::Standard, false, true);
        draw_hover_chip(&mut cv, ax + 334, by + 22, 64, 22, "复制参数", HoverTone::Standard, false, true);

        // BP recommendation row hover + star hover
        let ry = by + 56;
        let (rbg2, rbdr2, _) = resolve_box(HoverTone::CardRow, false, true);
        cv.fill_rect(ax, ry, aw, 44, rbg2);
        cv.stroke_rect(ax, ry, aw, 44, 1, rbdr2);
        draw_hover_chip(&mut cv, ax + 6, ry + 8, 22, 28, "★", HoverTone::Active, true, true);
        cv.draw_text_clipped("潮汐猎人  [3号位]  推荐行 + 独立星标 Hover 亮边", ax + 36, ry + 15, 320, 10.2, C_IVORY);
        cv.draw_text_right("56.8%", ax + aw - 10, ry + 15, 11.0, C_WIN_POS);

        let _ = about;
    }

    cv.img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.3.3 unified hover audit grid: {} ({}x{})",
        out_path.display(),
        w,
        h
    );
    Ok(())
}

/// Real-PNG `1587092882651619597` (1936×1078) 9-cell rects inside the cropped Discord screenshot.
fn real_1587092882651619597_cell_rects() -> [dbt::core::midway::mom_place::PixelRect; 9] {
    use dbt::core::midway::mom_place::PixelRect;
    let mut rects = [PixelRect::new(0, 0, 0, 0); 9];
    for (idx, slot) in rects.iter_mut().enumerate() {
        let row = (idx / 3) as i32;
        let col = (idx % 3) as i32;
        let x0 = 28 + col * 611;
        let y0 = 553 + row * 128;
        *slot = PixelRect::new(x0, y0, x0 + 603, y0 + 116);
    }
    rects
}

/// Render the v0.3.5 visual verification composite (`1600 × 940`, <= 1800px wide):
/// - Top: Real 3×3 socket-picker screenshot (`1587092882651619597`) with all 9 visual `filled/total`
///   badges and the final `support_all` recommendation box (skipping full `slot0` Power Treads).
/// - Bottom: Shop priority border tiers (Primary `主攻`/`快合完` thick bright vs Secondary muted thin,
///   2nd Bracer whole-column direct buy `护腕 · 505g`, and Eldritch red frame + `邪异` badge).
pub fn cmd_render_v035_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::midway::mom_place::{PixelRect, Place, Shot};
    use dbt::core::midway::pregame;

    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/rin/.rin/work/fulcrum-v035/v035_verify_preview.png"));
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let db_bytes = std::fs::read(repo_root.join("assets/midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&db_bytes)?;

    let main_png = PathBuf::from(
        "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1587092882651619597/input/0-image.png",
    );
    let rgba = image::open(&main_png)
        .map_err(|e| format!("open {}: {e}", main_png.display()))?
        .to_rgba8();
    let shot = Shot::from_rgba_scaled(rgba.width(), rgba.height(), rgba.as_raw(), 0);
    let rects = real_1587092882651619597_cell_rects();
    let gears = pregame::scan_socket_picker_gears_in_rects(&shot, &rects);

    let names = [
        "动力鞋", "神杖", "红锤", "祭品", "玲珑心", "法术棱镜", "风杖", "空槽", "空槽",
    ];
    let bag_ids = [
        "item_power_treads",
        "item_ultimate_scepter",
        "item_dc_phylactery",
        "item_vladmir",
        "item_octarine_core",
        "item_dc_spell_prism",
        "item_cyclone",
    ];
    let mut slots9: [Option<String>; 9] = Default::default();
    for (i, id) in bag_ids.iter().enumerate() {
        slots9[i] = Some((*id).to_string());
    }
    let (affix_id, affix_zh) = ("item_dark_carnival_affix_support_all", "强化增幅");

    let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
    let board = dbt::core::midway::recommend::build_recommendation_board(
        &db,
        "npc_dota_hero_hoodwink",
        dbt::core::midway::data::Archetype::Magic,
        &[],
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    let overlay = pregame::resolve_socket_picker_overlay(
        &place,
        &db,
        &board,
        "npc_dota_hero_hoodwink",
        12,
        &slots9,
        &[],
        false,
        false,
        &[],
        &[],
        Some(&gears),
        affix_id,
        affix_zh,
    );

    println!("1587092882651619597 9-cell visual gears:");
    for (i, g) in gears.iter().enumerate() {
        println!(
            "  slot{i} ({}): {}/{} (empty={})",
            names[i],
            g.filled,
            g.total(),
            g.empty
        );
    }
    let overlay_lbl = dbt::core::i18n::format_socket_hint(Language::ZhCn, &overlay.tag);
    println!(
        "  support_all recommendation: slot={:?} label={}",
        overlay.target_slot, overlay_lbl
    );

    // Optional check on v0211 4K fixture if present
    let v0211_path = fixture_path("v0211_socket_picker_4k.png");
    if v0211_path.is_file() {
        let rgba2 = image::open(&v0211_path)
            .map_err(|e| format!("open {}: {e}", v0211_path.display()))?
            .to_rgba8();
        let shot2 = Shot::from_rgba_scaled(rgba2.width(), rgba2.height(), rgba2.as_raw(), 0);
        let place2 = Place::of(PixelRect::new(0, 0, shot2.w, shot2.h));
        let gears2 = pregame::scan_socket_picker_gears(&shot2, &place2);
        let summary2: Vec<String> = gears2
            .iter()
            .enumerate()
            .map(|(i, g)| format!("s{i}={}/{}", g.filled, g.total()))
            .collect();
        println!("v0211_socket_picker_4k gears: {}", summary2.join(", "));
    }

    // Compose visual preview sheet (1600 × 940, strictly <= 1800px)
    let sheet_w = 1600u32;
    let sheet_h = 940u32;
    let mut cv = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    cv.draw_text_clipped(
        "Fulcrum v0.3.5 验收拼图 · 3×3 视觉齿轮扫描 (跳过满槽动力鞋) · 商店分级边框 · 第 2 个护腕整列直框 · 邪异正常配方框(无冗余红标)",
        20,
        12,
        1560,
        14.0,
        Rgba([232, 197, 116, 255]),
    );

    // ── Section 1: Real 3×3 Socket Picker Crop ──
    cv.draw_text_clipped(
        "(1) 真实截图 1587092882651619597 · 9/9 视觉齿轮扫描 & support_all 推荐结果",
        20,
        38,
        1560,
        12.0,
        C_ASH,
    );
    let crop_x = 0u32;
    let crop_y = 330u32;
    let crop_w = rgba.width().min(1936);
    let crop_h = (rgba.height().saturating_sub(crop_y)).min(635);
    let cropped = image::imageops::crop_imm(&rgba, crop_x, crop_y, crop_w, crop_h).to_image();

    let dst_x = 20i32;
    let dst_y = 60i32;
    let dst_w = 1560u32;
    let scale = dst_w as f32 / crop_w as f32;
    let dst_h = (crop_h as f32 * scale).round() as u32;
    cv.blit_rgba(&cropped, dst_x, dst_y, dst_w, dst_h);
    cv.stroke_rect(dst_x, dst_y, dst_w as i32, dst_h as i32, 1, C_BRONZE_DIM);

    let rec_slot = overlay.target_slot.map(|u| u as usize);
    let c_gold = Rgba([232, 197, 116, 255]);
    let c_red = Rgba([239, 71, 71, 255]);
    let c_teal = Rgba([56, 196, 188, 255]);
    let c_muted_gold = Rgba([176, 154, 108, 200]);
    let c_muted_teal = Rgba([76, 148, 144, 190]);
    let c_cursed_bg = Rgba([185, 32, 32, 248]);

    for (i, r) in rects.iter().enumerate() {
        let bx = dst_x + ((r.left as f32 - crop_x as f32) * scale).round() as i32;
        let by = dst_y + ((r.top as f32 - crop_y as f32) * scale).round() as i32;
        let bw = (((r.right - r.left) as f32) * scale).round() as i32;
        let bh = (((r.bottom - r.top) as f32) * scale).round() as i32;
        let g = gears[i];
        let is_rec = rec_slot == Some(i);
        let is_full = g.total() > 0 && g.empty == 0;
        let is_empty_slot = g.total() == 0;

        let (frame_col, thickness) = if is_rec {
            (c_gold, 3)
        } else if is_full {
            (Rgba([239, 71, 71, 220]), 2)
        } else if is_empty_slot {
            (Rgba([110, 110, 118, 140]), 1)
        } else {
            (Rgba([56, 196, 188, 190]), 2)
        };
        cv.stroke_rect(bx, by, bw, bh, thickness, frame_col);

        let status = if is_rec {
            format!("★ 推荐 slot{i} {} {}/{} (空{})", names[i], g.filled, g.total(), g.empty)
        } else if is_full {
            format!("slot{i} {} {}/{} · 满槽跳过", names[i], g.filled, g.total())
        } else if is_empty_slot {
            format!("slot{i} 空槽 0/0")
        } else {
            format!("slot{i} {} {}/{} · 空{}槽", names[i], g.filled, g.total(), g.empty)
        };
        let badge_w = ((cv.measure_text(&status, 10.5) as i32) + 16).min(bw - 12);
        let badge_h = 20i32;
        let px = bx + bw - badge_w - 6;
        let py = by + 6;
        cv.fill_rect(px, py, badge_w, badge_h, Rgba([14, 17, 23, 240]));
        cv.stroke_rect(px, py, badge_w, badge_h, 1, frame_col);
        let text_col = if is_rec {
            c_gold
        } else if is_full {
            c_red
        } else if is_empty_slot {
            C_ASH
        } else {
            c_teal
        };
        cv.draw_text_centered(&status, px, py, badge_w, badge_h, 10.5, text_col);
    }

    // Banner noting full slot0 skip
    let banner_y = dst_y + dst_h as i32 + 8;
    cv.fill_rect(20, banner_y, 1560, 26, Rgba([22, 26, 34, 245]));
    cv.stroke_rect(20, banner_y, 1560, 26, 1, C_BRONZE_DIM);
    let rec_summary = format!(
        "实测断言: slot0(动力鞋)=3/3 满槽已硬过滤 | 最终推荐: slot{:?} ({}) | {} | 9/9 格全命中",
        rec_slot,
        rec_slot.map(|i| names[i]).unwrap_or("none"),
        overlay_lbl
    );
    cv.draw_text_clipped(&rec_summary, 32, banner_y + 6, 1536, 11.5, C_WIN_POS);

    // ── Section 2: Shop Priority Tier Borders Showcase ──
    let s2_y = banner_y + 42;
    cv.draw_text_clipped(
        "(2) 商店分级边框 & 新标注样式（对应 src/platform/midway_overlay.rs 精确颜色与线宽）",
        20,
        s2_y,
        1560,
        12.0,
        C_ASH,
    );

    let card_y = s2_y + 24;
    let card_h = 264i32;
    let card_w = 372i32;
    let cgap = 24i32;

    let draw_shop_mock = |cv: &mut Canvas,
                          x: i32,
                          title: &str,
                          subtitle: &str,
                          frame_col: Rgba<u8>,
                          fill_col: Rgba<u8>,
                          border_w: i32,
                          pill_text: &str,
                          pill_col: Rgba<u8>,
                          cursed: bool,
                          item_line1: &str,
                          item_line2: &str| {
        cv.fill_rect(x, card_y, card_w, card_h, Rgba([16, 19, 25, 255]));
        cv.stroke_rect(x, card_y, card_w, card_h, 1, C_BRONZE_DARK);
        cv.draw_text_clipped(title, x + 14, card_y + 12, card_w - 28, 12.0, C_IVORY);
        cv.draw_text_clipped(subtitle, x + 14, card_y + 32, card_w - 28, 9.8, C_ASH);

        // Simulated shop column box
        let bx = x + 36;
        let by = card_y + 78;
        let bw = card_w - 72;
        let bh = 152;
        cv.fill_rect(bx, by, bw, bh, fill_col);
        cv.stroke_rect(bx, by, bw, bh, border_w, frame_col);

        // Main pill label on top-left of box
        let pw = ((cv.measure_text(pill_text, 10.5) as i32) + 18).max(76);
        cv.fill_rect(bx, by - 22, pw, 20, Rgba([14, 17, 23, 246]));
        cv.stroke_rect(bx, by - 22, pw, 20, 1, pill_col);
        cv.draw_text_centered(pill_text, bx, by - 22, pw, 20, 10.5, pill_col);

        // Cursed badge on top-right when cursed == true
        if cursed {
            let cw = 48i32;
            cv.fill_rect(bx + bw - cw, by - 22, cw, 20, c_cursed_bg);
            cv.stroke_rect(bx + bw - cw, by - 22, cw, 20, 1, c_red);
            cv.draw_text_centered("邪异", bx + bw - cw, by - 22, cw, 20, 10.5, Rgba([255, 245, 245, 255]));
        }

        cv.draw_text_centered(item_line1, bx + 8, by + 34, bw - 16, 26, 14.0, C_IVORY);
        cv.draw_text_centered(item_line2, bx + 8, by + 72, bw - 16, 22, 10.8, pill_col);
    };

    // Mock 1: Primary (thick bright gold)
    draw_shop_mock(
        &mut cv,
        20,
        "A) 主攻 / 快合完（粗亮框 2.4px）",
        "completed>=65% 或 Top1 优先级目标",
        c_gold,
        Rgba([232, 197, 116, 34]),
        3,
        "主攻 · 快合完",
        c_gold,
        false,
        "玲珑心",
        "直买合成 · 差 1 件散件",
    );

    // Mock 2: Secondary (muted thin 1.35px)
    draw_shop_mock(
        &mut cv,
        20 + card_w + cgap,
        "B) 次级星标（柔和低饱和细框 1.35px）",
        "其余已星标目标保持可见但不抢焦点",
        c_muted_teal,
        Rgba([76, 148, 144, 15]),
        1,
        "散件 · 备选",
        c_muted_gold,
        false,
        "神秘法杖",
        "合→风杖（次级优先级）",
    );

    // Mock 3: 2nd Bracer whole-column match
    draw_shop_mock(
        &mut cv,
        20 + (card_w + cgap) * 2,
        "C) 第 2 个护腕（整列直框）",
        "need_only(bag+1) < need_only(bag) 不拆散件",
        c_teal,
        Rgba([56, 196, 188, 30]),
        2,
        "直买整列 · 合→大件",
        c_teal,
        false,
        "护腕 · 505g",
        "已有 1 个 · 仍需第 2 个",
    );

    // Mock 4: Eldritch cursed item follows normal recipe priority border (no redundant red frame/badge)
    draw_shop_mock(
        &mut cv,
        20 + (card_w + cgap) * 3,
        "D) 邪异散件（同普通配方优先级框）",
        "游戏原底已亮红 · 不叠红框/邪异标 · 仅过滤纯邪异强化卡",
        c_teal,
        Rgba([56, 196, 188, 30]),
        2,
        "合→大件",
        c_teal,
        false,
        "食人魔之斧",
        "正常配方高亮 · 零多余噪音",
    );

    cv.img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.3.5 verification preview: {} ({}x{})",
        out_path.display(),
        sheet_w,
        sheet_h
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use dbt::core::midway::data::MidwayDb;
    use dbt::core::midway::mom::game::{Game as MomGame, Skill};
    use dbt::core::midway::mom_engine::{
        embedded_mom_data_zh, recommend_skill_up_gsi_for_arch_with_live_plus,
    };
    use dbt::core::midway::mom_place::{PixelRect, Place, Shot};
    use dbt::core::midway::pregame;

    #[test]
    fn v035_real_socket_picker_png_9of9_regression() {
        let fixture = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1587092882651619597/input/0-image.png",
        );
        assert!(fixture.is_file(), "missing fixture: {}", fixture.display());
        let rgba = image::open(fixture)
            .expect("open 1587092882651619597 PNG")
            .to_rgba8();
        let shot = Shot::from_rgba_scaled(rgba.width(), rgba.height(), rgba.as_raw(), 0);
        let rects = super::real_1587092882651619597_cell_rects();
        let gears = pregame::scan_socket_picker_gears_in_rects(&shot, &rects);

        let expected: [(u8, u8); 9] = [
            (3, 3), // slot0: 动力鞋 (full)
            (4, 4), // slot1: 神杖 (full)
            (2, 3), // slot2: 红锤 (1 empty)
            (2, 4), // slot3: 祭品 (2 empty)
            (4, 4), // slot4: 玲珑心 (full)
            (2, 3), // slot5: 法术棱镜 (1 empty)
            (3, 3), // slot6: 风杖 (full)
            (0, 0), // slot7: empty
            (0, 0), // slot8: empty
        ];
        for (i, &(exp_filled, exp_total)) in expected.iter().enumerate() {
            assert_eq!(
                (gears[i].filled, gears[i].total()),
                (exp_filled, exp_total),
                "slot{i} visual gear mismatch on real PNG 1587092882651619597: got {:?}",
                gears[i]
            );
        }

        let db = MidwayDb::from_json(include_bytes!("../../assets/midway_data.json"))
            .expect("embedded midway db");
        let bag_ids = [
            "item_power_treads",
            "item_ultimate_scepter",
            "item_dc_phylactery",
            "item_vladmir",
            "item_octarine_core",
            "item_dc_spell_prism",
            "item_cyclone",
        ];
        let mut slots9: [Option<String>; 9] = Default::default();
        for (i, id) in bag_ids.iter().enumerate() {
            slots9[i] = Some((*id).to_string());
        }
        let (affix_id, affix_zh) = ("item_dark_carnival_affix_support_all", "强化增幅");

        let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
        let board = dbt::core::midway::recommend::build_recommendation_board(
            &db,
            "npc_dota_hero_hoodwink",
            dbt::core::midway::data::Archetype::Magic,
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let ov = pregame::resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_hoodwink",
            12,
            &slots9,
            &[],
            false,
            false,
            &[],
            &[],
            Some(&gears),
            affix_id,
            affix_zh,
        );
        assert_ne!(
            ov.target_slot,
            Some(0),
            "support_all must skip full slot0 (Power Treads), got {ov:?}"
        );
        let rec = ov.target_slot.expect("must recommend an open slot") as usize;
        assert!(
            gears[rec].empty > 0,
            "recommended slot{rec} must have empty socket(s), got {:?}",
            gears[rec]
        );
        assert_eq!(
            gears[rec].filled, 2,
            "among open slots (slot2=2/3, slot3=2/4, slot5=2/3), must pick highest filled valid item, got slot{rec} {:?}",
            gears[rec]
        );

        // Also cover v0211_socket_picker_4k.png if present.
        let v0211 = std::path::Path::new("target/verify_fixtures/v0211_socket_picker_4k.png");
        if v0211.is_file() {
            let rgba2 = image::open(v0211)
                .expect("open v0211_socket_picker_4k.png")
                .to_rgba8();
            let shot2 = Shot::from_rgba_scaled(rgba2.width(), rgba2.height(), rgba2.as_raw(), 0);
            let place2 = Place::of(PixelRect::new(0, 0, shot2.w, shot2.h));
            let gears2 = pregame::scan_socket_picker_gears(&shot2, &place2);
            let any_detected = gears2.iter().any(|g| g.total() > 0);
            assert!(
                any_detected,
                "v0211_socket_picker_4k.png must detect at least one socket gear, got {gears2:?}"
            );
        }
    }

    #[test]
    fn v035_real_kunkka_lv6_4k_screenshot_end_to_end_skill_up() {
        let fixture = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1587082112647823491/input/0-image.png",
        );
        if !fixture.exists() {
            return;
        }
        let rgba = image::open(fixture)
            .expect("open real Lv6 Kunkka 4K fixture")
            .to_rgba8();
        let shot = Shot::from_rgba_scaled(rgba.width(), rgba.height(), rgba.as_raw(), 0);
        let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
        let plus_btns = pregame::scan_hud_plus_buttons(&shot, &place);
        assert_eq!(
            plus_btns.len(),
            3,
            "real Lv6 Kunkka 4K fixture must detect 3 gold `+` buttons (Q/E/R), got: {plus_btns:?}"
        );

        let data = embedded_mom_data_zh();
        let db = MidwayDb::from_json(include_bytes!("../../assets/midway_data.json"))
            .expect("embedded midway db");
        let kunkka_arch_order = db.arch_skill_order("npc_dota_hero_kunkka", "kunkka_magic_ship");
        let real_kunkka_game = MomGame {
            hero: "npc_dota_hero_kunkka".into(),
            level: 6,
            skills: vec![
                Skill { name: "kunkka_torrent".into(), level: 2, ult: false, passive: false, active: true },
                Skill { name: "kunkka_tidebringer".into(), level: 3, ult: false, passive: false, active: true },
                Skill { name: "kunkka_x_marks_the_spot".into(), level: 0, ult: false, passive: false, active: false },
                Skill { name: "kunkka_admirals_rum".into(), level: 1, ult: false, passive: true, active: true },
                Skill { name: "kunkka_ghostship".into(), level: 0, ult: true, passive: false, active: false },
            ],
            ..MomGame::default()
        };
        let hint = recommend_skill_up_gsi_for_arch_with_live_plus(
            data,
            &real_kunkka_game,
            &[],
            kunkka_arch_order,
            0,
            &plus_btns,
            shot.w,
            shot.h,
        )
        .expect("real Lv6 Kunkka 4K fixture must emit valid skill-up recommendation");
        assert!(
            matches!(hint.key_label.as_str(), "Q" | "E" | "R"),
            "real Lv6 Kunkka must recommend Q/E/R (not W=3), got: {hint:?}"
        );
        assert!(
            pregame::resolve_hud_skill_rects(
                &place,
                hint.slot_index,
                hint.total_slots,
                hint.key_label == "R",
                &plus_btns,
            )
            .is_some(),
            "recommended skill slot must resolve to a real `+` rect on the 4K Kunkka screenshot"
        );
    }

    #[test]
    fn real_4k_r14_kez_socket_picker_gears_and_daedalus_pick() {
        let r14_path = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1588416592927260885/input/0-image.png",
        );
        if !r14_path.is_file() {
            return;
        }
        let rgba = image::open(r14_path)
            .expect("open R14 Kez 4K screenshot")
            .to_rgba8();
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            rgba.width(),
            rgba.height(),
            rgba.as_raw(),
            0,
        );
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );
        let gears = dbt::core::midway::pregame::scan_socket_picker_gears(&shot, &place);
        assert_eq!(
            gears[3],
            dbt::core::midway::pregame::SocketSlotVisual { filled: 2, empty: 1 },
            "R14 Daedalus (slot 3) must detect 2 red eldritch + 1 empty gear; got {:?}",
            gears
        );
        assert_eq!(gears[2].empty, 0, "R14 Satanic (slot 2) is 3/3 full");
        assert_eq!(gears[4].empty, 4, "R14 Watchers Gaze (slot 4) has 4 empty sockets");

        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");
        let slots: [Option<String>; 9] = [
            Some("item_power_treads".into()),
            Some("item_echo_sabre".into()),
            Some("item_satanic".into()),
            Some("item_greater_crit".into()),
            Some("item_watchers_gaze".into()),
            Some("item_ultimate_scepter".into()),
            None,
            None,
            None,
        ];
        let bag: Vec<String> = slots.iter().flatten().cloned().collect();
        let stars: std::collections::HashSet<String> = bag.iter().cloned().collect();
        let board = dbt::core::midway::recommend::build_recommendation_board(
            &db,
            "npc_dota_hero_kez",
            dbt::core::midway::data::Archetype::Physical,
            &bag,
            &stars,
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let ov = dbt::core::midway::pregame::resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_kez",
            14,
            &slots,
            &bag,
            true,
            true,
            &[],
            &[],
            Some(&gears),
            "item_stat_bonus",
            "+50% 属性和被动加成",
        );
        assert_eq!(
            ov.kind,
            dbt::core::midway::pregame::SocketPickerKind::BestItem
        );
        assert_eq!(
            ov.target_slot,
            Some(3),
            "R14 Kez +50% stat_bonus must pick Daedalus (slot 3), NOT Watchers Gaze; got {:?}",
            ov
        );
        assert_eq!(ov.target_item_id.as_deref(), Some("item_greater_crit"));
    }

    #[test]
    fn pillar4_real4k_r12_kez_recycleseus_boxes_leave_card() {
        let r12_path = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1588412121656598608/input/0-image.png",
        );
        if !r12_path.is_file() {
            return;
        }
        let rgba = image::open(r12_path)
            .expect("open R12 Kez Recycleseus 4K screenshot")
            .to_rgba8();
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            rgba.width(),
            rgba.height(),
            rgba.as_raw(),
            0,
        );

        // 1. Verify bottom-HUD 6-slot visual dot scanner with GSI item slots:
        //    R12 Kez carries Magic Wand (slot 4) with 0 filled sockets, while Power Treads /
        //    Daedalus / Trident in slots 0..3 & 5 carry all filled sockets (`used_sockets > 0`).
        let gsi_slots: [Option<String>; 9] = [
            Some("item_power_treads".into()),
            Some("item_trident".into()),
            Some("item_greater_crit".into()),
            Some("item_echo_sabre".into()),
            Some("item_magic_wand".into()),
            Some("item_satanic".into()),
            None,
            None,
            None,
        ];
        let bar_slots =
            dbt::core::midway::mom_icons::scan_bar_inventory_and_sockets(&shot, Some(&gsi_slots));
        assert_eq!(
            bar_slots[4].item_id.as_deref(),
            Some("item_magic_wand"),
            "slot 4 must carry Magic Wand"
        );
        assert_eq!(
            bar_slots[4].used_sockets, 0,
            "R12 Kez Magic Wand (slot 4) must detect 0 filled sockets; got {:?}",
            bar_slots
        );
        assert!(
            bar_slots[0].used_sockets > 0
                && bar_slots[1].used_sockets > 0
                && bar_slots[2].used_sockets > 0,
            "Power Treads / Trident / Daedalus (slots 0..2) must detect used_sockets > 0; got {:?}",
            bar_slots
        );

        // 2. Run Recycleseus reward pipeline with the real visual bottom-bar socket scan:
        //    if local PP-OCR weights are present, run full `MomVisionEngine::analyze_shot`;
        //    otherwise construct the exact R12 Recycleseus 2-card (`scrap` + `leave`) overlay
        //    through `advise::reward` + `reward_to_overlay` and feed the live visual `bar_slots`.
        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");
        let bag: Vec<String> = gsi_slots.iter().flatten().cloned().collect();
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );

        let models_dir = super::default_models_dir();
        let mut sess =
            dbt::core::midway::MidwaySession::new_with_prefs(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_kez");
        sess.round = 12;
        sess.round_confirmed = true;
        sess.item_slots = gsi_slots.clone();
        sess.bag = bag.clone();

        if dbt::core::midway::ocr_nn::has_all_models(&models_dir) {
            let engine = dbt::core::midway::mom_engine::MomVisionEngine::load_from_dir(&models_dir)
                .expect("load local OCR models");
            let ctx = dbt::core::midway::mom::build::Ctx {
                hero: "npc_dota_hero_kez".into(),
                round: 12,
                bag: bag.clone(),
                ..Default::default()
            };
            let analysis = engine
                .analyze_shot(&shot, &ctx, 1.0)
                .expect("analyze R12 Kez Recycleseus 4K frame");
            assert!(
                analysis.reward.is_some(),
                "R12 Kez Recycleseus popup must be recognized"
            );
            sess.apply_mom_analysis(&db, analysis, 1000);
        } else {
            let mom = dbt::core::midway::mom_engine::embedded_mom_data_zh();
            let sc = dbt::core::midway::mom::read::Screen {
                ar: 16.0 / 9.0,
                lines: vec![
                    dbt::core::midway::mom::read::Line {
                        s: "SCRAP ITEM".into(),
                        raw: "报废物品".into(),
                        x: 0.36,
                        y: 0.42,
                        w: 0.12,
                        h: 0.025,
                    },
                    dbt::core::midway::mom::read::Line {
                        s: "LEAVE".into(),
                        raw: "离开".into(),
                        x: 0.62,
                        y: 0.42,
                        w: 0.08,
                        h: 0.025,
                    },
                ],
                icons: vec![],
                pins: vec![],
            };
            let ctx = dbt::core::midway::mom::build::Ctx {
                hero: "npc_dota_hero_kez".into(),
                round: 12,
                bag: bag.clone(),
                ..Default::default()
            };
            let raw_rew = dbt::core::midway::mom::advise::reward(mom, &sc, &ctx)
                .expect("Recycleseus 2-card dialog must parse");
            let rew_ov = dbt::core::midway::mom_engine::reward_to_overlay(&raw_rew, &place);
            sess.bar_item_sockets = bar_slots
                .iter()
                .filter_map(|s| s.item_id.clone().map(|id| (id, s.used_sockets, s.empty_sockets)))
                .collect();
            sess.reward = Some(rew_ov);
            sess.recompute(&db, 1000);
        }

        let rew = sess
            .overlay
            .reward
            .as_ref()
            .expect("Recycleseus reward overlay must be active");
        assert_eq!(rew.npc_en, "Recycleseus");
        assert!(
            !rew.skip,
            "Recycleseus must directly box Leave card (skip == false): {:?}",
            rew
        );
        assert!(
            rew.banner.is_none(),
            "Recycleseus must NOT show top skip banner: {:?}",
            rew
        );
        let pick_idx = rew
            .pick_idx
            .expect("Recycleseus must have pick_idx pointing to Leave card");
        assert_eq!(
            rew.cards[pick_idx].id, "leave",
            "R12 Kez Recycleseus with 0-socket Magic Wand must directly box right-side Leave card; got {:?}",
            rew
        );
    }

    #[test]
    fn v070_real4k_r3_mars_pogo_picks_augment_upgrader() {
        let pogo_path = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1588575550216081458/input/0-image.png",
        );
        if !pogo_path.is_file() {
            return;
        }
        let rgba = image::open(pogo_path)
            .expect("open R3 Mars Pogo 4K screenshot")
            .to_rgba8();
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            rgba.width(),
            rgba.height(),
            rgba.as_raw(),
            0,
        );
        let gsi_slots: [Option<String>; 9] = [
            Some("item_boots".into()),
            Some("item_boots_of_elves".into()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let bar_slots =
            dbt::core::midway::mom_icons::scan_bar_inventory_and_sockets(&shot, Some(&gsi_slots));
        assert_eq!(bar_slots[0].used_sockets, 0, "R3 Mars Boots has 0 used sockets");
        assert_eq!(
            bar_slots[1].used_sockets, 1,
            "R3 Mars Band of Elvenskin carries 1 filled green socket dot on the real 4K screenshot"
        );

        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");
        let bag: Vec<String> = gsi_slots.iter().flatten().cloned().collect();
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );

        let mut sess =
            dbt::core::midway::MidwaySession::new_with_prefs(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_mars");
        sess.round = 3;
        sess.round_confirmed = true;
        sess.item_slots = gsi_slots.clone();
        sess.bag = bag.clone();
        // Seed a stale false-positive Eldritch curse on 0-socket Boots to verify bar calibration purges it!
        sess.record_owned_aug(
            &db,
            dbt::core::midway::mom::build::OwnAug {
                id: "item_dark_carnival_affix_eldritch_attached".into(),
                tier: 1,
                on: Some("item_boots".into()),
            },
        );

        let models_dir = super::default_models_dir();
        if dbt::core::midway::ocr_nn::has_all_models(&models_dir) {
            let engine = dbt::core::midway::mom_engine::MomVisionEngine::load_from_dir(&models_dir)
                .expect("load local OCR models");
            let ctx = dbt::core::midway::mom::build::Ctx {
                hero: "npc_dota_hero_mars".into(),
                round: 3,
                bag: bag.clone(),
                ..Default::default()
            };
            let analysis = engine
                .analyze_shot(&shot, &ctx, 1.0)
                .expect("analyze R3 Mars Pogo 4K frame");
            assert!(
                analysis.reward.is_some(),
                "R3 Mars Pogo 3-pick dialog must be recognized on real 4K screenshot"
            );
            sess.apply_mom_analysis(&db, analysis, 1000);
        } else {
            let mom = dbt::core::midway::mom_engine::embedded_mom_data_zh();
            let sc = dbt::core::midway::mom::read::Screen {
                ar: 16.0 / 9.0,
                lines: vec![
                    dbt::core::midway::mom::read::Line {
                        s: "RANDOM AUGMENT".into(),
                        raw: "随机强化".into(),
                        x: 0.41,
                        y: 0.42,
                        w: 0.08,
                        h: 0.025,
                    },
                    dbt::core::midway::mom::read::Line {
                        s: "AUGMENT UPGRADER".into(),
                        raw: "强化升级工具".into(),
                        x: 0.54,
                        y: 0.42,
                        w: 0.08,
                        h: 0.025,
                    },
                    dbt::core::midway::mom::read::Line {
                        s: "AUGMENT CLEANSER".into(),
                        raw: "2个强化净化工具".into(),
                        x: 0.68,
                        y: 0.42,
                        w: 0.08,
                        h: 0.025,
                    },
                ],
                icons: vec![],
                pins: vec![],
            };
            let ctx = dbt::core::midway::mom::build::Ctx {
                hero: "npc_dota_hero_mars".into(),
                round: 3,
                bag: bag.clone(),
                ..Default::default()
            };
            let raw_rew = dbt::core::midway::mom::advise::reward(mom, &sc, &ctx)
                .expect("Pogo 3-card dialog must parse");
            let rew_ov = dbt::core::midway::mom_engine::reward_to_overlay(&raw_rew, &place);
            sess.bar_item_sockets = bar_slots
                .iter()
                .filter_map(|s| s.item_id.clone().map(|id| (id, s.used_sockets, s.empty_sockets)))
                .collect();
            sess.tracked_augs.clear();
            sess.reward = Some(rew_ov);
            sess.recompute(&db, 1000);
        }

        assert!(
            sess.tracked_augs.is_empty(),
            "0-socket bottom-bar visual scan must purge false Eldritch curse from tracked_augs: {:?}",
            sess.tracked_augs
        );
        let rew = sess
            .overlay
            .reward
            .as_ref()
            .expect("R3 Mars Pogo reward overlay must be active");
        assert_eq!(rew.npc_en, "Pogo");
        let pick_idx = rew.pick_idx.expect("Pogo must select a winning card");
        assert_eq!(
            rew.cards[pick_idx].id, "buy",
            "R3 Mars Pogo MUST recommend middle card 强化升级工具 (`buy`), NOT Cleanse! got: {:?}",
            rew
        );
        assert!(
            rew.cards[pick_idx].win_delta > 0.0,
            "Pogo buy win_delta must come from real visitor_stats (> 0): {:?}",
            rew.cards[pick_idx]
        );
    }

    #[test]
    fn v070_real4k_r4_mars_upgrade_modal_picks_phase_boots_socket() {
        let upg_path = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1588576316607832284/input/0-image.png",
        );
        if !upg_path.is_file() {
            return;
        }
        let rgba = image::open(upg_path)
            .expect("open R4 Mars AugmentUpgrade 4K screenshot")
            .to_rgba8();
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            rgba.width(),
            rgba.height(),
            rgba.as_raw(),
            0,
        );
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );
        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");

        let gsi_slots: [Option<String>; 9] = [
            Some("item_phase_boots".into()),
            Some("item_boots_of_elves".into()),
            Some("item_lifesteal".into()),
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let bag: Vec<String> = gsi_slots.iter().flatten().cloned().collect();

        // 1. Verify detailed per-socket visual scanner on real 4K pixels:
        //    - Slot 0 (Phase Boots): k=0 pure Eldritch curse (tier=0), k=1 T2 green Arena of Blood (cursed)
        //    - Slot 1 (Band of Elvenskin): k=0 T2 green God's Rebuke (cursed)
        //    - Slot 2 (Morbid Mask): 0 filled, 4 empty
        let (summary, detailed) = dbt::core::midway::pregame::scan_socket_picker_detailed(
            &shot,
            &place,
            &db,
            "npc_dota_hero_mars",
            &[],
        );
        assert_eq!(summary[0].filled, 2, "Phase Boots must scan 2 filled sockets: {:?}", summary[0]);
        assert_eq!(summary[1].filled, 1, "Band of Elvenskin must scan 1 filled socket: {:?}", summary[1]);
        assert_eq!(summary[2].filled, 0, "Morbid Mask must scan 0 filled sockets: {:?}", summary[2]);
        assert_eq!(summary[2].empty, 4, "Morbid Mask must scan 4 empty sockets: {:?}", summary[2]);

        assert!(
            detailed[0][0].is_pure_eldritch && detailed[0][0].is_cursed && detailed[0][0].tier == 0,
            "Slot 0 k=0 must be classified as standalone pure Eldritch curse: {:?}",
            detailed[0][0]
        );
        assert!(
            !detailed[0][1].is_pure_eldritch && detailed[0][1].tier == 1 && detailed[0][1].is_cursed,
            "Slot 0 k=1 must be classified as T1 (Green) cursed positive augment: {:?}",
            detailed[0][1]
        );
        assert!(
            detailed[0][1].matched_icon_id.is_some(),
            "Slot 0 k=1 must match official icon in midway_aug_icons.bin: {:?}",
            detailed[0][1]
        );
        assert!(
            !detailed[1][0].is_pure_eldritch && detailed[1][0].tier == 1 && detailed[1][0].is_cursed,
            "Slot 1 k=0 must be classified as T1 (Green) cursed positive augment: {:?}",
            detailed[1][0]
        );

        // 2. Full end-to-end pipeline (OCR + modal detection + session overlay):
        let mut sess =
            dbt::core::midway::MidwaySession::new_with_prefs(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_mars");
        sess.round = 4;
        sess.round_confirmed = true;
        sess.item_slots = gsi_slots.clone();
        sess.bag = bag.clone();

        let models_dir = super::default_models_dir();
        let analysis = if dbt::core::midway::ocr_nn::has_all_models(&models_dir) {
            let engine = dbt::core::midway::mom_engine::MomVisionEngine::load_from_dir(&models_dir)
                .expect("load local OCR models");
            let ctx = dbt::core::midway::mom::build::Ctx {
                hero: "npc_dota_hero_mars".into(),
                round: 4,
                bag: bag.clone(),
                ..Default::default()
            };
            let a = engine
                .analyze_shot(&shot, &ctx, 1.0)
                .expect("analyze R4 Mars AugmentUpgrade 4K frame");
            let sp = a
                .socket_picker_scan
                .as_ref()
                .expect("Real 4K OCR must detect `选择强化来升级` modal without preview card!");
            assert_eq!(
                sp.mode,
                dbt::core::midway::pregame::SocketPickerMode::Upgrade,
                "Modal mode must be SocketPickerMode::Upgrade"
            );
            a
        } else {
            dbt::core::midway::mom_engine::MomFrameAnalysis {
                shop: Default::default(),
                raw_reward: None,
                reward: None,
                hero_pick_scan: None,
                perk_modal_scan: None,
                socket_picker_scan: Some(dbt::core::midway::mom_engine::RawSocketPickerScan {
                    mode: dbt::core::midway::pregame::SocketPickerMode::Upgrade,
                    affix_id: String::new(),
                    affix_zh: String::new(),
                    tier: 0,
                    frame_rect: dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
                    x_shift: 0.0,
                    slot_gears: Some(summary),
                    detailed_gears: Some(detailed.clone()),
                    tooltip_occluded_slots: [false; 9],
                    snapped_gear_rects: None,
                }),
                visitor_item_picker_scan: None,
                hud_buff_auras: vec![],
                item_slots: gsi_slots.clone(),
                has_shard: false,
                has_scepter: false,
                has_live_frame: true,
                souvenirs: Vec::new(),
                souvenirs_high_conf: Vec::new(),
                mates: Vec::new(),
                lives: Some(3),
                teammate_inv: Vec::new(),
                bar_item_sockets: Vec::new(),
                bar_slot_dots: [(0, 0); 6],
                round: Some((4, true)),
                in_combat: false,
                combat_signal: dbt::core::midway::mom_engine::CombatSignal::ExplicitSafe,
                hero_from_screen: None,
                screen_lines: Vec::new(),
                hud_plus_buttons: Vec::new(),
            }
        };

        sess.apply_mom_analysis(&db, analysis.clone(), 1000);
        let sp_ov = sess
            .overlay
            .socket_picker
            .as_ref()
            .expect("AugmentUpgrade overlay must be emitted in Kit mode");
        // At R4, Phase Boots k=1 holds a low-impact Arena of Blood T1 socket (< 380g R4 reserve
        // threshold), so cross-round tool reservation correctly recommends clicking [x] to save
        // the Upgrade Tool rather than burning it early.
        assert_eq!(
            sp_ov.kind,
            dbt::core::midway::pregame::SocketPickerKind::Unusable,
            "At R4 with only a low-impact Arena of Blood T1 socket, Upgrade Tool must be reserved: {:?}",
            sp_ov
        );
        assert_eq!(
            sp_ov.tag,
            dbt::core::midway::pregame::SocketHintTag::NoUpgradeTarget
        );
        // When a high-value core affix sits on Phase Boots k=1 (e.g. tracked god-tier Spear/Rebuke
        // or item_stat_bonus), or when ranking the scanned board directly, slot 0 k=1 (Phase Boots)
        // must outrank disposable Band of Elvenskin (slot 1) with exact 4K socket geometry.
        let tracked_core_aug = vec![dbt::core::midway::mom::build::OwnAug {
            id: "item_dark_carnival_affix_mars_gods_rebuke_dc_crit_mult".into(),
            tier: 1,
            on: Some("item_phase_boots".into()),
        }];
        let mut detailed_core = detailed.clone();
        // Copy the real scanned God's Rebuke icon ID from slot 1 k=0 onto permanent Phase Boots k=1.
        detailed_core[0][1].matched_icon_id = detailed[1][0].matched_icon_id;
        let upg_core_ov = dbt::core::midway::pregame::resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &sess.board,
            dbt::core::midway::pregame::SocketPickerMode::Upgrade,
            "npc_dota_hero_mars",
            4,
            &gsi_slots,
            &bag,
            false,
            false,
            &[],
            &detailed_core,
            &tracked_core_aug,
            &[],
            0.0,
        );
        assert_eq!(
            upg_core_ov.kind,
            dbt::core::midway::pregame::SocketPickerKind::UpgradeSocket
        );
        assert_eq!(
            upg_core_ov.target_slot,
            Some(0),
            "Must highlight Phase Boots (slot 0, permanent kit item), NOT disposable Band of Elvenskin (slot 1): {:?}",
            upg_core_ov
        );
        assert_eq!(
            upg_core_ov.target_socket_k,
            Some(1),
            "Must highlight Phase Boots socket k=1, NOT k=0 pure Eldritch curse: {:?}",
            upg_core_ov
        );
        assert_eq!(
            upg_core_ov.target_item_id.as_deref(),
            Some("item_phase_boots")
        );
        let exp_rect = dbt::core::midway::pregame::socket_picker_gear_rect(&place, 0, 1);
        assert!(
            (upg_core_ov.rect.x - exp_rect.x).abs() < 1e-4
                && (upg_core_ov.rect.y - exp_rect.y).abs() < 1e-4
                && (upg_core_ov.rect.w - exp_rect.w).abs() < 1e-4
                && (upg_core_ov.rect.h - exp_rect.h).abs() < 1e-4,
            "Highlight box must match exact 4K single-socket rect {:?}, got {:?}",
            exp_rect,
            upg_core_ov.rect
        );

        // 3. AugmentCleanse mode on the same scanned board prefers cursed socket on permanent Phase Boots (slot 0)
        let cleanse_ov = dbt::core::midway::pregame::resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &sess.board,
            dbt::core::midway::pregame::SocketPickerMode::Cleanse,
            "npc_dota_hero_mars",
            4,
            &gsi_slots,
            &bag,
            false,
            false,
            &[],
            &detailed,
            &[],
            &[],
            0.0,
        );
        assert_eq!(
            cleanse_ov.kind,
            dbt::core::midway::pregame::SocketPickerKind::CleanseSocket
        );
        assert_eq!(
            cleanse_ov.target_slot,
            Some(0),
            "Cleanse must prioritize permanent Phase Boots (slot 0) over disposable Band of Elvenskin: {:?}",
            cleanse_ov
        );

        // 4. Switching Augments panel to Custom mode disables automatic 3×3 tool overlay
        sess.set_augments_mode(&db, dbt::core::model::MidwaySectionMode::Custom);
        assert!(
            sess.overlay.socket_picker.is_none(),
            "Augments Custom mode must suppress AugmentUpgrade 3×3 overlay"
        );
    }

    #[test]
    fn v070_real4k_mars_support_all_picks_6socket_consecration() {
        let crop_path = std::path::Path::new(
            "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1588583778685550622/input/0-image.png",
        );
        if !crop_path.is_file() {
            return;
        }
        let crop = image::open(crop_path)
            .expect("open Mars support_all 4K crop")
            .to_rgba8();
        // Composite the 2030×859 4K crop onto its calibrated 3836×2156 full-frame origin `(1658, 1065)`
        // so full-frame OCR (`选择槽孔应用这个强化至` + `强化增幅` T3 Rare) and 3×3 geometry run identically to live 4K.
        let mut canvas = image::RgbaImage::from_pixel(3836, 2156, image::Rgba([12, 14, 18, 255]));
        image::imageops::overlay(&mut canvas, &crop, 1658, 1065);
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            canvas.width(),
            canvas.height(),
            canvas.as_raw(),
            0,
        );
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );
        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");

        let gsi_slots: [Option<String>; 9] = [
            Some("item_phase_boots".into()),
            Some("item_ultimate_scepter".into()),
            Some("item_pipe".into()),
            Some("item_wind_waker".into()),
            Some("item_ristuls_devotion".into()),
            Some("item_dc_fairy_trinket".into()),
            None,
            None,
            None,
        ];
        let bag: Vec<String> = gsi_slots.iter().flatten().cloned().collect();

        // 1. Verify true per-socket visual scanning & 4-tier color mapping (Green=T1, Blue=T2, Purple=T3, Orange=T4):
        //    - Slot 0 (Phase Boots): k=0 EMPTY, k=1 Blue(T2) cursed Arena, k=2 Orange(T4) Dauntless
        //    - Slot 3 (Wind Waker): 3 filled + 1 empty
        //    - Slot 4 (Ristul's Devotion): k=0 Green(T1) Spear, k=1 Pure Eldritch eye, 4 empty (k=2..5)
        //    - Slot 5 (Fairy Trinket): k=0 Orange(T4), k=1 Purple(T3) cursed Arena
        let (summary, detailed) = dbt::core::midway::pregame::scan_socket_picker_detailed(
            &shot,
            &place,
            &db,
            "npc_dota_hero_mars",
            &[],
        );
        assert_eq!(summary[0].filled, 2, "Phase Boots must scan 2 filled: {:?}", summary[0]);
        assert_eq!(summary[0].empty, 1, "Phase Boots must scan 1 empty (k=0): {:?}", summary[0]);
        assert_eq!(
            detailed[0].iter().map(|g| g.socket_k).collect::<Vec<_>>(),
            vec![1, 2],
            "Phase Boots filled sockets must preserve true indices [1, 2] (k=0 is empty!): {:?}",
            detailed[0]
        );
        assert_eq!(detailed[0][0].tier, 2, "Phase Boots k=1 Blue rim must classify as T2: {:?}", detailed[0][0]);
        assert_eq!(detailed[0][1].tier, 4, "Phase Boots k=2 Orange rim must classify as T4: {:?}", detailed[0][1]);
        assert_eq!(summary[3].filled, 3, "Wind Waker must scan 3 filled: {:?}", summary[3]);
        assert_eq!(summary[3].empty, 1, "Wind Waker must scan 1 empty: {:?}", summary[3]);
        assert_eq!(summary[4].filled, 2, "Ristul's Devotion must scan 2 filled: {:?}", summary[4]);
        assert_eq!(summary[4].empty, 4, "Ristul's Devotion must scan 4 empty: {:?}", summary[4]);
        assert_eq!(detailed[4][0].tier, 1, "Ristul's k=0 Green rim must classify as T1: {:?}", detailed[4][0]);
        assert!(
            detailed[4][1].is_pure_eldritch && detailed[4][1].tier == 0,
            "Ristul's k=1 red eye must classify as pure Eldritch curse: {:?}",
            detailed[4][1]
        );
        assert_eq!(detailed[5][0].tier, 4, "Fairy Trinket k=0 Orange rim must classify as T4: {:?}", detailed[5][0]);
        assert_eq!(detailed[5][1].tier, 3, "Fairy Trinket k=1 Purple rim must classify as T3: {:?}", detailed[5][1]);

        // 2. End-to-end OCR + modal detection + session overlay at midgame (R8):
        let mut sess =
            dbt::core::midway::MidwaySession::new_with_prefs(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_mars");
        sess.round = 8;
        sess.round_confirmed = true;
        sess.item_slots = gsi_slots.clone();
        sess.bag = bag.clone();

        let models_dir = super::default_models_dir();
        let analysis = if dbt::core::midway::ocr_nn::has_all_models(&models_dir) {
            let engine = dbt::core::midway::mom_engine::MomVisionEngine::load_from_dir(&models_dir)
                .expect("load local OCR models");
            let ctx = dbt::core::midway::mom::build::Ctx {
                hero: "npc_dota_hero_mars".into(),
                round: 8,
                bag: bag.clone(),
                ..Default::default()
            };
            let a = engine
                .analyze_shot(&shot, &ctx, 1.0)
                .expect("analyze Mars support_all 4K frame");
            let sp = a
                .socket_picker_scan
                .as_ref()
                .expect("Real 4K OCR must detect `选择槽孔应用这个强化至` + `强化增幅`");
            assert_eq!(sp.mode, dbt::core::midway::pregame::SocketPickerMode::Apply);
            assert_eq!(sp.affix_id, "item_dark_carnival_affix_support_all");
            assert_eq!(sp.tier, 3, "Preview card `稀有 +25%` must parse as tier 3");
            a
        } else {
            dbt::core::midway::mom_engine::MomFrameAnalysis {
                shop: Default::default(),
                raw_reward: None,
                reward: None,
                hero_pick_scan: None,
                perk_modal_scan: None,
                socket_picker_scan: Some(dbt::core::midway::mom_engine::RawSocketPickerScan {
                    mode: dbt::core::midway::pregame::SocketPickerMode::Apply,
                    affix_id: "item_dark_carnival_affix_support_all".into(),
                    affix_zh: "强化增幅".into(),
                    tier: 3,
                    frame_rect: dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
                    x_shift: 0.0,
                    slot_gears: Some(summary),
                    detailed_gears: Some(detailed.clone()),
                    tooltip_occluded_slots: [false; 9],
                    snapped_gear_rects: None,
                }),
                visitor_item_picker_scan: None,
                hud_buff_auras: vec![],
                item_slots: gsi_slots.clone(),
                has_shard: false,
                has_scepter: true,
                has_live_frame: true,
                souvenirs: Vec::new(),
                souvenirs_high_conf: Vec::new(),
                mates: Vec::new(),
                lives: Some(3),
                teammate_inv: Vec::new(),
                bar_item_sockets: Vec::new(),
                bar_slot_dots: [(0, 0); 6],
                round: Some((8, true)),
                in_combat: false,
                combat_signal: dbt::core::midway::mom_engine::CombatSignal::ExplicitSafe,
                hero_from_screen: None,
                screen_lines: Vec::new(),
                hud_plus_buttons: Vec::new(),
            }
        };

        sess.apply_mom_analysis(&db, analysis, 2000);
        let sp_ov = sess
            .overlay
            .socket_picker
            .as_ref()
            .expect("Apply overlay must be emitted for support_all");
        assert_eq!(sp_ov.kind, dbt::core::midway::pregame::SocketPickerKind::BestItem);
        assert_eq!(
            sp_ov.target_slot,
            Some(4),
            "Must recommend Row 2 Col 2 (slot 4) 6-socket Ristul's Devotion, NOT slot 3 Wind Waker or slot 0 Phase Boots: {:?}",
            sp_ov
        );
        assert_eq!(
            sp_ov.target_item_id.as_deref(),
            Some("item_ristuls_devotion")
        );

        // 3. Shop consistency on the EXACT same 6-item board: T3 `support_all` (1600g) must NOT be bought!
        let kit_items: Vec<String> = sess.board.kits[0].kit.items.to_vec();
        let shop_ctx = dbt::core::midway::augment::AugmentCtx {
            hero_npc: "npc_dota_hero_mars",
            archetype_id: &sess.selected_archetype_id,
            round: 8,
            bag: &bag,
            starred_targets: &kit_items,
            has_scepter: true,
            detailed_gears: Some(&detailed),
            item_slots: Some(&gsi_slots),
            slot_visuals: Some(&summary),
            ..Default::default()
        };
        let prof = db.classify_arch_skills("npc_dota_hero_mars", &sess.selected_archetype_id);
        let gv = dbt::core::midway::augment::evaluate_augment_gold_value(
            &db,
            &shop_ctx,
            &prof,
            "item_dark_carnival_affix_support_all",
            3,
            false,
            1600,
        );
        let occ = dbt::core::midway::augment::permanent_socket_occ_cost(&db, &shop_ctx);
        assert!(
            gv.total_gold < 1600.0 + occ,
            "On this weak-socket board, T3 support_all EV ({:.0}g) must stay well below 1600g + {:.0}g occ cost: {gv:?}",
            gv.total_gold,
            occ
        );
    }

    #[test]
    fn v076_real4k_screenshot1_cursed_rim_and_oracle_replace() {
        let Ok(path_str) = std::env::var("FULCRUM_TEST_SCREENSHOT_1") else {
            return;
        };
        let img_path = std::path::Path::new(&path_str);
        if !img_path.is_file() {
            return;
        }
        let rgba = image::open(img_path)
            .expect("open real 4K Oracle Apply screenshot")
            .to_rgba8();
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            rgba.width(),
            rgba.height(),
            rgba.as_raw(),
            0,
        );
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );
        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");

        let (summary, detailed) = dbt::core::midway::pregame::scan_socket_picker_detailed(
            &shot,
            &place,
            &db,
            "npc_dota_hero_oracle",
            &[],
        );

        // slot 5 (Octarine Core): [k0: T4 cursed=true, k1: T1 cursed=false, k2: T1 cursed=false, k3: T2 cursed=false]
        assert_eq!(detailed[5].len(), 4, "slot5 Octarine must scan 4 filled gears: {:?}", detailed[5]);
        assert!(
            detailed[5][0].tier == 4 && detailed[5][0].is_cursed && !detailed[5][0].is_pure_eldritch,
            "slot5 k0 must be T4 cursed: {:?}",
            detailed[5][0]
        );
        assert!(
            detailed[5][1].tier == 1 && !detailed[5][1].is_cursed,
            "slot5 k1 must be T1 clean: {:?}",
            detailed[5][1]
        );
        assert!(
            detailed[5][2].tier == 1 && !detailed[5][2].is_cursed,
            "slot5 k2 must be T1 clean: {:?}",
            detailed[5][2]
        );
        assert!(
            detailed[5][3].tier == 2 && !detailed[5][3].is_cursed,
            "slot5 k3 must be T2 clean: {:?}",
            detailed[5][3]
        );

        // slot 2 (Spell Prism): [k0: T2 clean, k1: T1 clean, k2: T2 clean]
        assert_eq!(detailed[2].len(), 3, "slot2 Spell Prism must scan 3 filled gears: {:?}", detailed[2]);
        assert!(detailed[2][0].tier == 2 && !detailed[2][0].is_cursed, "slot2 k0: {:?}", detailed[2][0]);
        assert!(detailed[2][1].tier == 1 && !detailed[2][1].is_cursed, "slot2 k1: {:?}", detailed[2][1]);
        assert!(detailed[2][2].tier == 2 && !detailed[2][2].is_cursed, "slot2 k2: {:?}", detailed[2][2]);

        // slot 0 (Guardian Greaves): first two sockets cursed=true
        assert!(detailed[0].len() >= 2, "slot0 Guardian Greaves gears: {:?}", detailed[0]);
        assert!(detailed[0][0].is_cursed && detailed[0][1].is_cursed, "slot0 k0/k1 must be cursed: {:?}", detailed[0]);

        // End-to-end Oracle R14 Rare (+75%) item_stat_bonus recommendation -> ReplaceSocket slot 5 k=1
        let hero = "npc_dota_hero_oracle";
        let board = dbt::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            hero,
            dbt::core::midway::data::Archetype::Frontline,
            "oracle_oracle_purifying_flames",
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let slots: [Option<String>; 9] = [
            Some("item_guardian_greaves".into()),
            Some("item_ristuls_devotion".into()),
            Some("item_dc_spell_prism".into()),
            Some("item_wind_waker".into()),
            Some("item_ultimate_scepter".into()),
            Some("item_octarine_core".into()),
            None,
            None,
            None,
        ];
        let bag: Vec<String> = slots.iter().flatten().cloned().collect();
        let rec = dbt::core::midway::pregame::resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&summary),
            Some(&detailed),
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            3,
            "物品属性加成",
            &[],
            &[],
            0.0,
        );
        assert_eq!(rec.kind, dbt::core::midway::pregame::SocketPickerKind::ReplaceSocket);
        assert_eq!(rec.target_slot, Some(5), "Must recommend slot 5 Octarine Core: {rec:?}");
        assert_eq!(rec.target_socket_k, Some(1), "Must target slot 5 k=1 T1 clean socket: {rec:?}");
    }

    #[test]
    fn v076_real4k_screenshot10_event_npc_ancient_and_pixel_calibrations() {
        let Ok(path_str) = std::env::var("FULCRUM_TEST_SCREENSHOT_10") else {
            return;
        };
        let img_path = std::path::Path::new(&path_str);
        if !img_path.is_file() {
            return;
        }
        let rgba = image::open(img_path)
            .expect("open real 4K EventNPC Ancient Apply screenshot")
            .to_rgba8();
        let shot = dbt::core::midway::mom_place::Shot::from_rgba_scaled(
            rgba.width(),
            rgba.height(),
            rgba.as_raw(),
            0,
        );
        let place = dbt::core::midway::mom_place::Place::of(
            dbt::core::midway::mom_place::PixelRect::new(0, 0, shot.w, shot.h),
        );
        let db = dbt::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");

        // 1. Verify EventNPC Ancient (`远古`, tier 5) preview card parsing (ZH leading-number lines)
        let mom = dbt::core::midway::mom_engine::embedded_mom_data_zh();
        let tongue = mom.tongue.as_ref().expect("zh tongue");
        let raw_lines = vec![
            dbt::core::midway::mom::read::Line {
                s: "憨包的冷却时间减少".into(),
                x: 0.65,
                y: 0.515,
                w: 0.08,
                h: 0.015,
                raw: String::new(),
            },
            dbt::core::midway::mom::read::Line {
                s: "+9% 冷却时间减少".into(),
                x: 0.65,
                y: 0.535,
                w: 0.08,
                h: 0.014,
                raw: String::new(),
            },
            dbt::core::midway::mom::read::Line {
                s: "-30 作用范围".into(),
                x: 0.65,
                y: 0.553,
                w: 0.07,
                h: 0.014,
                raw: String::new(),
            },
            dbt::core::midway::mom::read::Line {
                s: "远古".into(),
                x: 0.65,
                y: 0.575,
                w: 0.03,
                h: 0.014,
                raw: String::new(),
            },
            dbt::core::midway::mom::read::Line {
                s: "选择槽孔应用这个强化至".into(),
                x: 0.62,
                y: 0.625,
                w: 0.14,
                h: 0.016,
                raw: String::new(),
            },
        ];
        let translated = tongue.screen(raw_lines);
        assert!(
            dbt::core::midway::pregame::detect_socket_picker_modal(&translated).is_some(),
            "Modal title must be detected"
        );
        let sc = dbt::core::midway::mom::read::Screen {
            ar: 16.0 / 9.0,
            lines: translated,
            ..Default::default()
        };
        let aug = dbt::core::midway::mom::read::read_socket_picker_augment(
            mom,
            &sc,
            "npc_dota_hero_sniper",
        )
        .expect("must parse EventNPC Ancient tonko_cooldown_reduction");
        assert_eq!(
            aug.id,
            "item_dark_carnival_affix_event_npc_tonko_cooldown_reduction"
        );
        assert_eq!(aug.tier, 5, "Ancient rarity must parse as tier 5");

        // 2. Verify all 9 cells & detailed gears on real 4K Screenshot 10
        let (summary, detailed) = dbt::core::midway::pregame::scan_socket_picker_detailed(
            &shot,
            &place,
            &db,
            "npc_dota_hero_sniper",
            &[],
        );

        let totals: Vec<(u8, u8)> = summary.iter().map(|s| (s.total(), s.empty)).collect();
        assert_eq!(
            totals,
            vec![
                (3, 0), // [0] Power Treads
                (3, 0), // [1] Eul
                (1, 1), // [2] Mask of Madness
                (4, 2), // [3] Ballista
                (3, 0), // [4] Daedalus
                (3, 2), // [5] Desolator
                (1, 0), // [6] Reaver (desaturated filled)
                (0, 0), // [7] empty
                (0, 0), // [8] empty
            ],
            "Exact total/empty socket counts on Shot10: {totals:?}"
        );

        // [0] Treads: k0 T1, k1 T1, k2 T3+cursed
        assert_eq!(detailed[0].len(), 3);
        assert!(detailed[0][0].tier == 1 && !detailed[0][0].is_cursed);
        assert!(detailed[0][1].tier == 1 && !detailed[0][1].is_cursed);
        assert!(detailed[0][2].tier == 3 && detailed[0][2].is_cursed && !detailed[0][2].is_pure_eldritch);

        // [1] Eul: k0 T1, k1 pure_eldritch, k2 T1
        assert_eq!(detailed[1].len(), 3);
        assert!(detailed[1][0].tier == 1 && !detailed[1][0].is_cursed);
        assert!(detailed[1][1].is_pure_eldritch && detailed[1][1].tier == 0);
        assert!(detailed[1][2].tier == 1 && !detailed[1][2].is_cursed);

        // [3] Ballista: k0 T1+cursed, k3 T4 clean (k1, k2 empty)
        assert_eq!(detailed[3].len(), 2);
        assert_eq!(detailed[3][0].socket_k, 0);
        assert!(detailed[3][0].tier == 1 && detailed[3][0].is_cursed);
        assert_eq!(detailed[3][1].socket_k, 3);
        assert!(detailed[3][1].tier == 4 && !detailed[3][1].is_cursed);

        // [4] Daedalus: k0 T1, k1 pure_eldritch, k2 T2+cursed
        assert_eq!(detailed[4].len(), 3);
        assert!(detailed[4][0].tier == 1 && !detailed[4][0].is_cursed);
        assert!(detailed[4][1].is_pure_eldritch && detailed[4][1].tier == 0);
        assert!(detailed[4][2].tier == 2 && detailed[4][2].is_cursed);

        // [5] Desolator: k0 T4 clean uncursed (k1, k2 empty)
        assert_eq!(detailed[5].len(), 1);
        assert_eq!(detailed[5][0].socket_k, 0);
        assert!(detailed[5][0].tier == 4 && !detailed[5][0].is_cursed);

        // [6] Reaver: desaturated greyscale filled -> non-overwritable (not clean T1)
        assert_eq!(detailed[6].len(), 1);
        assert!(
            detailed[6][0].is_pure_eldritch || detailed[6][0].is_cursed,
            "Desaturated backpack Reaver socket must not be classified as clean overwritable T1: {:?}",
            detailed[6][0]
        );

        // 3. End-to-end SocketPickerOverlay recommendation for Ancient EventNPC augment
        let hero = "npc_dota_hero_sniper";
        let board = dbt::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            hero,
            dbt::core::midway::data::Archetype::Physical,
            "",
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let slots: [Option<String>; 9] = [
            Some("item_power_treads".into()),
            Some("item_cyclone".into()),
            Some("item_mask_of_madness".into()),
            Some("item_dc_ballista".into()),
            Some("item_greater_crit".into()),
            Some("item_desolator".into()),
            Some("item_reaver".into()),
            None,
            None,
        ];
        let bag: Vec<String> = slots.iter().flatten().cloned().collect();
        let rec = dbt::core::midway::pregame::resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            10,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&summary),
            Some(&detailed),
            &[],
            &aug.id,
            aug.tier as u8,
            "憨包的冷却时间减少",
            &[],
            &[],
            0.0,
        );
        assert_ne!(
            rec.kind,
            dbt::core::midway::pregame::SocketPickerKind::Unusable,
            "EventNPC Ancient augment must produce a usable placement recommendation: {rec:?}"
        );
        assert!(
            matches!(rec.target_slot, Some(2) | Some(3) | Some(5)),
            "Expected Ballista (3), Mask of Madness (2), or Desolator (5) open socket, got: {rec:?}"
        );
        println!("Shot10 rec: {rec:?}");
    }
}
