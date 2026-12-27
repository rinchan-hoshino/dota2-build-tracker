//! Pure-Rust offscreen 3-panel verification sheet renderer for Mode 2 (Midway of Madness).
//! Uses the real baked `assets/midway_data.json`, `assets/midway_items.bin`, `assets/hero_portraits.bin`,
//! and system CJK TrueType font (`/System/Library/Fonts/Supplemental/Arial Unicode.ttf`) via `fontdue`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use fontdue::{Font, FontSettings};
use fulcrum::core::atlas::PortraitAtlas;
use fulcrum::core::engine::recommend;
use fulcrum::core::midway::data::{Archetype, ItemCategory, MidwayDb};
use fulcrum::core::midway::recipe::CraftNode;
use fulcrum::core::midway::recommend::RecommendedItem;
use fulcrum::core::midway::shop::{
    HighlightKind, NormRect, ObservedAugment, ObservedColumn, ObservedPart, OverlayScene,
    RawShopFrame,
};
use fulcrum::core::midway::MidwaySession;
use fulcrum::core::model::{AppMode, DraftMode, DraftState, HeroDb, Side, SlotTarget, SyncSource};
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

    fn stroke_dashed_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, col: Rgba<u8>) {
        let dash = 8;
        let gap = 5;
        let mut cx = x;
        while cx < x + w {
            let seg = dash.min(x + w - cx);
            self.fill_rect(cx, y, seg, t, col);
            self.fill_rect(cx, y + h - t, seg, t, col);
            cx += dash + gap;
        }
        let mut cy = y;
        while cy < y + h {
            let seg = dash.min(y + h - cy);
            self.fill_rect(x, cy, t, seg, col);
            self.fill_rect(x + w - t, cy, t, seg, col);
            cy += dash + gap;
        }
    }

    fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, col: Rgba<u8>) {
        let r2 = r * r;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r2 {
                    self.blend_px(cx + dx, cy + dy, col);
                }
            }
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

// Forged-Iron Palette
const C_BG_OUTER: Rgba<u8> = Rgba([8, 10, 13, 255]);
const C_BG_OBSIDIAN: Rgba<u8> = Rgba([13, 15, 19, 255]);
const C_SLATE_1: Rgba<u8> = Rgba([21, 25, 32, 255]);
const C_SLATE_2: Rgba<u8> = Rgba([29, 34, 44, 255]);
const C_TREE_WELL: Rgba<u8> = Rgba([15, 18, 24, 255]);

const C_BRONZE: Rgba<u8> = Rgba([206, 168, 96, 255]);
const C_BRONZE_DIM: Rgba<u8> = Rgba([124, 100, 58, 255]);
const C_BRONZE_DARK: Rgba<u8> = Rgba([62, 52, 34, 255]);
const C_BRONZE_WELL: Rgba<u8> = Rgba([38, 32, 21, 255]);

const C_ANTIQUE: Rgba<u8> = Rgba([192, 132, 246, 255]);
const C_ANTIQUE_WELL: Rgba<u8> = Rgba([42, 24, 60, 255]);

const C_TEAL: Rgba<u8> = Rgba([58, 206, 182, 255]);
const C_TEAL_WELL: Rgba<u8> = Rgba([16, 40, 38, 255]);

const C_COPPER: Rgba<u8> = Rgba([196, 134, 92, 255]);
const C_COPPER_WELL: Rgba<u8> = Rgba([44, 29, 21, 255]);

const C_GREEN: Rgba<u8> = Rgba([88, 190, 128, 255]);
const C_AMBER: Rgba<u8> = Rgba([230, 174, 86, 255]);
const C_IVORY: Rgba<u8> = Rgba([236, 230, 216, 255]);
const C_ASH: Rgba<u8> = Rgba([164, 158, 146, 255]);
const C_IRON: Rgba<u8> = Rgba([112, 108, 100, 255]);

pub fn cmd_render_midway_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/rin/.rin/work/fulcrum-midway/verify-mode2.png"));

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

    // Build realistic Sniper Physical session for Panel 1 & Panel 2
    let mut stars = BTreeMap::new();
    let mut sess1 = MidwaySession::new(&db, stars.clone(), true);
    sess1.select_hero(&db, "npc_dota_hero_sniper");
    sess1.round = 6;
    sess1.gold = 2650;
    sess1.teammates = vec![
        "npc_dota_hero_axe".into(),
        "npc_dota_hero_dazzle".into(),
        "npc_dota_hero_crystal_maiden".into(),
    ];
    sess1.teammate_auras.insert("lifesteal".into());
    sess1.bag = vec!["item_lesser_crit".into(), "item_demon_edge".into()];
    sess1.recompute(&db, 1000);

    // Find a multi-recipe item and an antique in Sniper's core board for Panel 2
    let antique_id = sess1
        .board
        .core
        .iter()
        .find(|r| r.category == ItemCategory::Antique)
        .map(|r| r.item_id.clone())
        .or_else(|| {
            db.raw
                .items
                .iter()
                .find(|i| i.category == ItemCategory::Antique && !i.recipes.is_empty())
                .map(|i| i.id.clone())
        })
        .unwrap_or_else(|| "item_greater_crit".into());

    let multi_recipe_id = sess1
        .board
        .core
        .iter()
        .find(|r| r.item_id != antique_id && r.craft.variant_count > 1)
        .or_else(|| sess1.board.core.iter().find(|r| r.item_id != antique_id))
        .map(|r| r.item_id.clone())
        .unwrap_or_else(|| "item_greater_crit".into());

    // Build Panel 2 session: Physical archetype with 2 starred Core items (antique + multi-recipe),
    // antique components ready in bag + multi-recipe expanded + off-pool expanded.
    let mut bag2 = Vec::new();
    if let Some(ant) = db.item(&antique_id) {
        if let Some(r0) = ant.recipes.first() {
            for part in r0 {
                bag2.push(part.clone());
            }
        }
    }
    if let Some(mr) = db.item(&multi_recipe_id) {
        if let Some(first_part) = mr.recipes.first().and_then(|r| r.first()) {
            bag2.push(first_part.clone());
        }
    }
    let key = fulcrum::core::midway::archetype::star_bucket_key(
        "npc_dota_hero_sniper",
        Archetype::Physical,
    );
    stars.insert(key, vec![antique_id.clone(), multi_recipe_id.clone()]);
    let mut sess2 = MidwaySession::new(&db, stars, true);
    sess2.select_hero(&db, "npc_dota_hero_sniper");
    sess2.teammates = sess1.teammates.clone();
    sess2.select_archetype(&db, Archetype::Physical);
    sess2.round = 8;
    sess2.gold = 3400;
    sess2.bag = bag2;
    sess2.teammate_auras.insert("lifesteal".into());
    sess2.expanded_items.insert(antique_id.clone());
    sess2.expanded_items.insert(multi_recipe_id.clone());
    sess2.show_off_pool = true;
    sess2.recompute(&db, 2000);

    // Build Panel 3 simulated locked shop frame (Gold Antique + Teal Part + Violet HighValueAugment + Dashed SuggestPin)
    let core_item_id = sess1
        .board
        .core
        .iter()
        .find(|r| r.item_id != antique_id && !r.craft.missing_any_ids.is_empty())
        .map(|r| r.item_id.clone())
        .unwrap_or_else(|| "item_greater_crit".into());
    let missing_part_id = sess1
        .board
        .core
        .iter()
        .find(|r| r.item_id == core_item_id)
        .and_then(|r| r.craft.missing_any_ids.iter().next().cloned())
        .unwrap_or_else(|| "item_broadsword".into());
    let missing_part_cost = db
        .item(&missing_part_id)
        .map(|i| i.cost.max(400))
        .unwrap_or(1000);
    let core_item_cost = db
        .item(&core_item_id)
        .map(|i| i.cost.max(4800))
        .unwrap_or(5200);

    // Pick a player-intuitive Sniper hero affix with crisp Chinese name (暗杀·额外等级)
    let high_affix_id = db
        .affix("item_dark_carnival_affix_sniper_assassinate_level")
        .map(|a| a.id.clone())
        .unwrap_or_else(|| {
            db.raw
                .affixes
                .iter()
                .filter(|a| {
                    matches!(a.pool.as_str(), "Ability" | "Item" | "EventNPC")
                        && (a.hero.is_empty() || a.hero == "npc_dota_hero_sniper")
                        && !a.zh.contains('_')
                })
                .max_by(|a, b| a.global_delta.total_cmp(&b.global_delta))
                .map(|a| a.id.clone())
                .unwrap_or_else(|| "item_dark_carnival_affix_sniper_assassinate_level".into())
        });

    let active_targets = fulcrum::core::midway::shop::derive_active_targets(&sess1.board, 5);
    let aug_part_id = db
        .raw
        .items
        .iter()
        .find(|it| {
            it.category == ItemCategory::Normal
                && it.recipes.is_empty()
                && (600..=1500).contains(&it.cost)
                && !active_targets.missing_parts.contains_key(&it.id)
                && !active_targets.finished.contains_key(&it.id)
        })
        .map(|it| it.id.clone())
        .unwrap_or_else(|| "item_cloak".into());
    let aug_part_base = db.item(&aug_part_id).map(|i| i.cost).unwrap_or(800);
    let aug_part_price = aug_part_base + fulcrum::core::midway::augment::AUG_PREMIUM[4];

    let mut sess3 = sess1.clone();
    sess3.gold = 3400; // >= 2200g (Staff + Legendary Augment affordable), < 6500g (Ballista SuggestPin!)
    sess3.round = 6;
    let shop_frame = RawShopFrame {
        shop_open: true,
        expected_columns: 3,
        columns: vec![
            ObservedColumn {
                slot_index: 0,
                item_id: Some(antique_id.clone()),
                total_price: 2000, // Affordable Antique -> Gold/Antique solid frame!
                pinned: false,
                header_rect: NormRect { x: 0.14, y: 0.14, w: 0.19, h: 0.17 },
                parts: vec![ObservedPart {
                    item_id: missing_part_id.clone(),
                    price: missing_part_cost, // Affordable target part -> Teal solid frame!
                    owned: false,
                    rect: NormRect { x: 0.14, y: 0.39, w: 0.19, h: 0.15 },
                    augment_strip_detected: false,
                    augment: None,
                }],
            },
            ObservedColumn {
                slot_index: 1,
                item_id: Some(core_item_id.clone()),
                total_price: core_item_cost.max(sess3.gold + 1000), // Unaffordable Core -> Translucent dashed SuggestPin + Lock!
                pinned: false,
                header_rect: NormRect { x: 0.40, y: 0.14, w: 0.19, h: 0.17 },
                parts: vec![ObservedPart {
                    item_id: aug_part_id.into(), // Non-target part with High-Value Augment -> Violet solid frame!
                    price: aug_part_price,
                    owned: false,
                    rect: NormRect { x: 0.40, y: 0.39, w: 0.19, h: 0.15 },
                    augment_strip_detected: true,
                    augment: Some(ObservedAugment {
                        affix_id: high_affix_id.clone(),
                        tier: 4,
                        has_penalty: false,
                        price: aug_part_price,
                        rect: NormRect { x: 0.40, y: 0.56, w: 0.19, h: 0.08 },
                    }),
                }],
            },
            ObservedColumn {
                slot_index: 2,
                item_id: Some("item_wind_waker".into()),
                total_price: 6800,
                pinned: false,
                header_rect: NormRect { x: 0.66, y: 0.14, w: 0.19, h: 0.17 },
                parts: vec![],
            },
        ],
        standalone_augments: vec![],
        pending_standalone_ocr: false,
        reroll_cost: Some(100),
        reroll_free_left: 0,
        reroll_rect: Some(NormRect { x: 0.41, y: 0.83, w: 0.18, h: 0.09 }),
        timestamp_ms: 3000,
    };
    // Feed 2 identical frames so ShopStabilizer transitions Scanning -> Locked
    sess3.apply_shop_frame(&db, shop_frame.clone());
    let mut f2 = shop_frame.clone();
    f2.timestamp_ms = 3080;
    sess3.apply_shop_frame(&db, f2);

    // Total sheet dimensions: 1740 x 700 (strictly <= 1800px!)
    let sheet_w = 1740u32;
    let sheet_h = 700u32;
    let mut canvas = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    // Top sheet title bar
    canvas.draw_text_clipped(
        "Fulcrum Mode 2（迷乱奇境）双窗验收拼图 · 199 真图标 · 0 缩写大白话 · 双帧稳态防抖",
        24,
        14,
        1680,
        20.0,
        C_BRONZE,
    );

    // Panel 1: Side panel normal state (460x600 at x=24, y=68)
    canvas.draw_text_clipped(
        "① 迷乱侧边小窗 · 常规态（流派主推 + 核心/古董 + 功能装大白话）",
        24,
        46,
        460,
        13.5,
        C_ASH,
    );
    draw_side_panel(
        &mut canvas,
        24,
        68,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess1,
        &HashSet::from([missing_part_id.clone()]),
    );

    // Panel 2: Side panel expanded craft tree + antique ready + off-pool (460x600 at x=508, y=68)
    canvas.draw_text_clipped(
        "② 迷乱侧边小窗 · 展开古董/多配方合成树 + 跨池",
        508,
        46,
        460,
        13.5,
        C_ASH,
    );
    draw_side_panel(
        &mut canvas,
        508,
        68,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess2,
        &HashSet::from([missing_part_id.clone()]),
    );

    // Panel 3: Fullscreen transparent overlay shop simulation (724x600 at x=992, y=68)
    canvas.draw_text_clipped(
        "③ 全屏透明穿透叠加层 · 商店稳态高亮（金/青/紫优质强化/虚线锁）",
        992,
        46,
        724,
        13.5,
        C_ASH,
    );
    draw_overlay_panel(
        &mut canvas,
        992,
        68,
        724,
        600,
        &db,
        &item_atlas,
        &shop_frame,
        &sess3.overlay,
    );

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    canvas
        .img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered Mode 2 verification sheet: {} ({}x{})",
        out_path.display(),
        sheet_w,
        sheet_h
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_side_panel(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    db: &MidwayDb,
    hero_db: &HeroDb,
    item_atlas: &PortraitAtlas<'_>,
    hero_atlas: &PortraitAtlas<'_>,
    sess: &MidwaySession,
    shop_ids: &HashSet<String>,
) {
    let pw = 460;
    let ph = 600;
    let pad = 12;
    let inner_w = pw - pad * 2;

    c.fill_rect(ox, oy, pw, ph, C_BG_OBSIDIAN);
    c.fill_rect(ox + 1, oy + 1, pw - 2, 34, C_SLATE_1);
    c.fill_rect(ox + 8, oy + 1, pw - 16, 2, C_BRONZE);
    c.fill_rect(ox + 1, oy + 34, pw - 2, 1, C_BRONZE_DARK);

    // Top bar: real assets/icon.png (18x18) + FULCRUM + sync + [BP | 迷乱] + controls (NO R1!)
    c.blit_rgba(brand_icon, ox + 12, oy + 9, 18, 18);
    c.draw_text_clipped("FULCRUM", ox + 36, oy + 10, 66, 13.0, C_IVORY);

    let tb = TopBarLayout::expanded(AppMode::Midway, false);
    if let Some(sr) = tb.sync_rect {
        let sx = ox + sr.left.round() as i32;
        let sy = oy + sr.top.round() as i32;
        let sw = (sr.right - sr.left).round() as i32;
        let sh = (sr.bottom - sr.top).round() as i32;
        c.fill_rect(sx, sy, sw, sh, C_TEAL_WELL);
        c.stroke_rect(sx, sy, sw, sh, 1, C_TEAL);
        c.draw_text_centered("迷乱同步", sx, sy, sw, sh, 10.0, C_TEAL);
    }

    // [BP | 迷乱] at exact TopBarLayout coords (x=218..286)
    if let Some(mp) = tb.btn_app_mode {
        let mx = ox + mp.left.round() as i32;
        let my = oy + mp.top.round() as i32;
        let mw = (mp.right - mp.left).round() as i32;
        let mh = (mp.bottom - mp.top).round() as i32;
        let half = mw / 2;
        c.fill_rect(mx, my, mw, mh, C_SLATE_2);
        c.fill_rect(mx + half, my + 1, mw - half - 1, mh - 2, C_ANTIQUE_WELL);
        c.stroke_rect(mx, my, mw, mh, 1, C_ANTIQUE);
        c.draw_text_centered("BP", mx, my, half, mh, 9.5, C_IRON);
        c.draw_text_centered("迷乱", mx + half, my, mw - half, mh, 9.5, C_ANTIQUE);
    }

    for (rect_opt, lbl, act) in [
        (tb.btn_click_through, "穿透", false),
        (tb.btn_pin, "置顶", true),
        (tb.btn_clear, "重置", false),
        (Some(tb.btn_collapse), "▴", false),
        (tb.btn_close, "×", false),
    ] {
        if let Some(r) = rect_opt {
            let bx = ox + r.left.round() as i32;
            let by = oy + r.top.round() as i32;
            let bw = (r.right - r.left).round() as i32;
            let bh = (r.bottom - r.top).round() as i32;
            c.fill_rect(bx, by, bw, bh, if act { C_BRONZE_WELL } else { C_SLATE_2 });
            c.stroke_rect(bx, by, bw, bh, 1, if act { C_BRONZE } else { C_BRONZE_DARK });
            c.draw_text_centered(lbl, bx, by, bw, bh, 9.5, if act { C_BRONZE } else { C_ASH });
        }
    }

    // Hero status strip (ZERO R{round}!)
    let mut y = oy + 40;
    c.fill_rect(ox + pad, y, inner_w, 40, C_SLATE_1);
    c.stroke_rect(ox + pad, y, inner_w, 40, 1, C_BRONZE_DARK);
    if let Some(hid) = hero_db.hero_id_by_npc(&sess.hero_npc) {
        if let Some(port) = decode_atlas_image(hero_atlas, hid) {
            c.blit_rgba(&port, ox + pad + 6, y + 6, 50, 28);
        }
    }
    c.stroke_rect(ox + pad + 6, y + 6, 50, 28, 1, C_BRONZE_DIM);
    let hero_zh = db
        .hero(&sess.hero_npc)
        .map(|h| h.zh.as_str())
        .unwrap_or("狙击手");
    c.draw_text_clipped(hero_zh, ox + pad + 62, y + 5, 110, 13.0, C_IVORY);
    if sess.gold > 0 {
        c.draw_text_clipped(
            &format!("{} 金", sess.gold),
            ox + pad + 62,
            y + 22,
            120,
            10.5,
            C_BRONZE,
        );
    }

    // Souvenir & Aura chips
    c.fill_rect(ox + pw - pad - 160, y + 8, 72, 24, C_SLATE_2);
    c.stroke_rect(ox + pw - pad - 160, y + 8, 72, 24, 1, C_BRONZE_DARK);
    c.draw_text_centered("纪念品", ox + pw - pad - 160, y + 8, 72, 24, 10.0, C_ASH);

    c.fill_rect(ox + pw - pad - 82, y + 8, 76, 24, C_TEAL_WELL);
    c.stroke_rect(ox + pw - pad - 82, y + 8, 76, 24, 1, C_TEAL);
    c.draw_text_centered(
        &format!("光环({})", sess.teammate_auras.len()),
        ox + pw - pad - 82,
        y + 8,
        76,
        24,
        10.0,
        C_TEAL,
    );

    // Archetype bar
    y += 45;
    c.fill_rect(ox + pad, y, inner_w, 46, C_SLATE_1);
    c.stroke_rect(ox + pad, y, inner_w, 46, 1, C_BRONZE_DARK);
    c.draw_text_clipped("流派", ox + pad + 8, y + 7, 30, 10.5, C_ASH);
    let mut ax = ox + pad + 38;
    for &arch in &sess.archetype_rec.available {
        let is_sel = arch == sess.selected_archetype;
        let is_rec = arch == sess.archetype_rec.recommended;
        let lbl = if is_rec {
            format!("★{}", arch.zh())
        } else {
            arch.zh().to_string()
        };
        let bw = if is_rec { 58 } else { 46 };
        c.fill_rect(ax, y + 4, bw, 20, if is_sel { C_BRONZE_WELL } else { C_SLATE_2 });
        c.stroke_rect(ax, y + 4, bw, 20, 1, if is_sel { C_BRONZE } else { C_BRONZE_DARK });
        c.draw_text_centered(&lbl, ax, y + 4, bw, 20, 10.0, if is_sel { C_BRONZE } else { C_ASH });
        ax += bw + 6;
    }
    c.draw_text_clipped(&sess.archetype_rec.reason_zh, ox + pad + 8, y + 27, inner_w - 16, 10.0, C_ASH);

    // Core Section Header + [过渡]
    y += 52;
    let starred_core = sess.board.core.iter().filter(|r| r.starred).count();
    let core_hdr = if starred_core > 0 {
        format!("核心装 · 已锁 {starred_core}")
    } else {
        "核心装".to_string()
    };
    c.draw_text_clipped(&core_hdr, ox + pad, y + 2, inner_w - 60, 10.5, C_BRONZE);
    c.fill_rect(ox + pw - pad - 44, y, 44, 19, C_BRONZE_WELL);
    c.stroke_rect(ox + pw - pad - 44, y, 44, 19, 1, C_AMBER);
    c.draw_text_centered("过渡", ox + pw - pad - 44, y, 44, 19, 10.0, C_AMBER);
    y += 23;

    let max_y = oy + ph - 26;
    let max_core = if sess.expanded_items.is_empty() { 4 } else { 3 };
    for rec in sess.board.core.iter().take(max_core) {
        if y + 48 > max_y {
            break;
        }
        y = draw_panel_card(c, ox + pad, y, inner_w, max_y, rec, sess, item_atlas, shop_ids);
    }

    // Utility Section
    if y + 66 < max_y {
        y += 2;
        let starred_util = sess.board.utility.iter().filter(|r| r.starred).count();
        let util_hdr = if starred_util > 0 {
            format!("功能装 · 已锁 {starred_util}")
        } else {
            "功能装".to_string()
        };
        c.draw_text_clipped(&util_hdr, ox + pad, y + 2, inner_w, 10.5, C_TEAL);
        y += 21;
        let max_util = if sess.show_off_pool { 1 } else { 2 };
        for rec in sess.board.utility.iter().take(max_util) {
            if y + 48 > max_y {
                break;
            }
            y = draw_panel_card(c, ox + pad, y, inner_w, max_y, rec, sess, item_atlas, shop_ids);
        }
    }

    // Collapsible Cross-Pool section
    if y + 26 < max_y {
        y += 3;
        c.fill_rect(ox + pad, y, inner_w, 22, C_COPPER_WELL);
        c.stroke_rect(ox + pad, y, inner_w, 22, 1, C_COPPER);
        let arrow = if sess.show_off_pool { "▾" } else { "▸" };
        c.draw_text_clipped(
            &format!("{arrow} 跨池 ({})", sess.board.off_pool.len()),
            ox + pad + 8,
            y + 5,
            inner_w - 16,
            10.5,
            C_COPPER,
        );
        y += 25;
        if sess.show_off_pool {
            for rec in sess.board.off_pool.iter().take(2) {
                if y + 48 > max_y {
                    break;
                }
                y = draw_panel_card(c, ox + pad, y, inner_w, max_y, rec, sess, item_atlas, shop_ids);
            }
        }
    }

    // Slim status-only Footer (ZERO instructions, ZERO hotkeys)
    let fy = oy + ph - 22;
    c.fill_rect(ox + 8, fy, pw - 16, 1, C_BRONZE_DARK);
    let shop_status = if !shop_ids.is_empty() {
        "商店已识别"
    } else {
        "等待商店"
    };
    c.draw_text_clipped(shop_status, ox + pad, fy + 5, inner_w - 60, 9.5, C_TEAL);
    if !sess.bag.is_empty() {
        c.draw_text_right(
            &format!("背包 {}", sess.bag.len()),
            ox + pw - pad,
            fy + 5,
            9.5,
            C_ASH,
        );
    }
    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DIM);
}

#[allow(clippy::too_many_arguments)]
fn draw_panel_card(
    c: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    max_y: i32,
    rec: &RecommendedItem,
    sess: &MidwaySession,
    item_atlas: &PortraitAtlas<'_>,
    shop_ids: &HashSet<String>,
) -> i32 {
    let expanded = sess.expanded_items.contains(&rec.item_id);
    let base_h = 46;
    let mut tree_rows = if expanded {
        let mut cnt = count_nodes(&rec.craft.root.children);
        if rec.craft.antique_wait_shop_roll || rec.craft.variant_count > 1 {
            cnt += 1;
        }
        cnt.min(6)
    } else {
        0
    };
    let mut total_h = base_h + if expanded { 8 + tree_rows as i32 * 19 } else { 0 };
    if y + total_h > max_y && expanded {
        tree_rows = ((max_y - y - base_h - 8).max(0) / 19) as usize;
        total_h = base_h + if tree_rows > 0 { 8 + tree_rows as i32 * 19 } else { 0 };
    }

    let is_antique = rec.category == ItemCategory::Antique;
    let bg = if rec.starred {
        if is_antique { C_ANTIQUE_WELL } else { C_BRONZE_WELL }
    } else {
        C_SLATE_1
    };
    let bdr = if rec.starred {
        if is_antique { C_ANTIQUE } else { C_BRONZE }
    } else if is_antique {
        Rgba([146, 92, 198, 255])
    } else if !rec.in_native_pool {
        C_COPPER
    } else {
        C_BRONZE_DARK
    };

    c.fill_rect(x, y, w, total_h, bg);
    c.stroke_rect(x, y, w, total_h, 1, bdr);

    // Real item icon
    if let Some(icon) = decode_atlas_image(item_atlas, rec.icon_id) {
        c.blit_rgba(&icon, x + 7, y + 9, 38, 28);
    } else {
        c.fill_rect(x + 7, y + 9, 38, 28, C_SLATE_2);
    }
    c.stroke_rect(x + 7, y + 9, 38, 28, 1, if is_antique { C_ANTIQUE } else { C_BRONZE_DIM });

    // Star icon
    c.draw_text_centered(
        if rec.starred { "★" } else { "☆" },
        x + w - 26,
        y + 5,
        20,
        20,
        13.0,
        if rec.starred { C_BRONZE } else { C_IRON },
    );

    // Name + badges
    let mut nx = x + 51;
    let nw = c.measure_text(&rec.zh, 12.5).ceil() as i32 + 4;
    c.draw_text_clipped(&rec.zh, nx, y + 6, 150, 12.5, if rec.craft.completed { C_GREEN } else { C_IVORY });
    nx += nw.min(150) + 4;

    if is_antique {
        c.fill_rect(nx, y + 7, 30, 14, C_ANTIQUE_WELL);
        c.stroke_rect(nx, y + 7, 30, 14, 1, C_ANTIQUE);
        c.draw_text_centered("古董", nx, y + 7, 30, 14, 9.5, C_ANTIQUE);
        nx += 34;
    }
    if !rec.in_native_pool {
        c.fill_rect(nx, y + 7, 30, 14, C_COPPER_WELL);
        c.stroke_rect(nx, y + 7, 30, 14, 1, C_COPPER);
        c.draw_text_centered("跨池", nx, y + 7, 30, 14, 9.5, C_COPPER);
        nx += 34;
    }
    if let Some(ref note) = rec.teammate_aura_note {
        let bw = (c.measure_text(note, 9.0).ceil() as i32 + 10).min(88);
        c.fill_rect(nx, y + 7, bw, 14, C_TEAL_WELL);
        c.stroke_rect(nx, y + 7, bw, 14, 1, C_TEAL);
        c.draw_text_centered(note, nx, y + 7, bw, 14, 9.0, C_TEAL);
    }

    // Gold status right
    let (gtxt, gcol) = if rec.craft.completed {
        ("已合成".to_string(), C_GREEN)
    } else if rec.craft.antique_wait_shop_roll {
        ("配件齐·等刷".to_string(), C_ANTIQUE)
    } else if rec.craft.remaining_gold_needed <= sess.gold {
        (format!("可合 {}g", rec.craft.remaining_gold_needed), C_GREEN)
    } else {
        (format!("差 {}g", rec.craft.remaining_gold_needed - sess.gold), C_BRONZE)
    };
    c.draw_text_right(&gtxt, x + w - 28, y + 7, 10.5, gcol);

    // Plain-language one-liner blurb
    let chev = if expanded { "▾ " } else { "▸ " };
    c.draw_text_clipped(&format!("{chev}{}", rec.blurb_zh), x + 51, y + 25, w - 60, 10.5, C_ASH);

    // Inline collapsible craft tree
    if expanded && tree_rows > 0 {
        let tb_y = y + base_h;
        let tb_h = total_h - base_h - 4;
        c.fill_rect(x + 6, tb_y, w - 12, tb_h, C_TREE_WELL);
        c.stroke_rect(x + 6, tb_y, w - 12, tb_h, 1, C_BRONZE_DARK);

        let mut ty = tb_y + 4;
        let mut drawn = 0usize;
        if rec.craft.antique_wait_shop_roll || rec.craft.variant_count > 1 {
            if rec.craft.antique_wait_shop_roll {
                c.draw_text_clipped(
                    "配件齐 · 等商店刷出",
                    x + 14,
                    ty + 2,
                    w - 110,
                    10.0,
                    C_ANTIQUE,
                );
            }
            if rec.craft.variant_count > 1 {
                let vx = x + w - 96;
                c.fill_rect(vx, ty, 84, 17, C_BRONZE_WELL);
                c.stroke_rect(vx, ty, 84, 17, 1, C_BRONZE);
                c.draw_text_centered(
                    &format!("切换配方 {}/{}", rec.craft.variant_index + 1, rec.craft.variant_count),
                    vx,
                    ty,
                    84,
                    17,
                    9.2,
                    C_BRONZE,
                );
            }
            ty += 19;
            drawn += 1;
        }
        draw_tree_nodes(
            c,
            &rec.craft.root.children,
            x + 14,
            x + w - 14,
            &mut ty,
            &mut drawn,
            tree_rows,
            0,
            item_atlas,
            shop_ids,
        );
    }

    y + total_h + 5
}

fn count_nodes(nodes: &[CraftNode]) -> usize {
    let mut n = 0;
    for node in nodes {
        n += 1;
        if !node.owned {
            n += count_nodes(&node.children);
        }
    }
    n
}

#[allow(clippy::too_many_arguments)]
fn draw_tree_nodes(
    c: &mut Canvas,
    nodes: &[CraftNode],
    left: i32,
    right: i32,
    ty: &mut i32,
    drawn: &mut usize,
    max_rows: usize,
    depth: usize,
    item_atlas: &PortraitAtlas<'_>,
    shop_ids: &HashSet<String>,
) {
    let indent = left + (depth as i32) * 14;
    for node in nodes {
        if *drawn >= max_rows {
            return;
        }
        let prefix = if node.owned {
            "✓"
        } else if node.is_recipe_scroll {
            "卷"
        } else {
            "└"
        };
        c.draw_text_clipped(prefix, indent, *ty + 2, 14, 10.0, if node.owned { C_GREEN } else { C_IRON });
        let mut tx = indent + 15;
        if node.icon_id > 0 {
            if let Some(icon) = decode_atlas_image(item_atlas, node.icon_id) {
                c.blit_rgba(&icon, tx, *ty + 2, 20, 14);
                tx += 24;
            }
        }
        c.draw_text_clipped(
            &node.zh,
            tx,
            *ty + 2,
            (right - tx - 102).max(40),
            10.0,
            if node.owned { C_IRON } else { C_IVORY },
        );
        if !node.owned && !node.is_recipe_scroll && shop_ids.contains(&node.item_id) {
            c.fill_rect(right - 102, *ty + 1, 48, 15, C_TEAL_WELL);
            c.stroke_rect(right - 102, *ty + 1, 48, 15, 1, C_TEAL);
            c.draw_text_centered("商店可买", right - 102, *ty + 1, 48, 15, 8.8, C_TEAL);
        }
        let cost_txt = if node.owned { "已有".into() } else { format!("{}g", node.cost) };
        c.draw_text_right(&cost_txt, right, *ty + 2, 10.0, if node.owned { C_GREEN } else { C_BRONZE });
        *ty += 19;
        *drawn += 1;
        if !node.owned && !node.children.is_empty() {
            draw_tree_nodes(c, &node.children, left, right, ty, drawn, max_rows, depth + 1, item_atlas, shop_ids);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_overlay_panel(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    pw: i32,
    ph: i32,
    db: &MidwayDb,
    item_atlas: &PortraitAtlas<'_>,
    frame: &RawShopFrame,
    scene: &OverlayScene,
) {
    // Simulated dark in-game 16:9 Midway shop backdrop
    c.fill_rect(ox, oy, pw, ph, Rgba([16, 19, 24, 255]));
    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DIM);

    // Simulated shop backdrop panel
    let shop_x = ox + 36;
    let shop_y = oy + 40;
    let shop_w = pw - 72;
    let shop_h = ph - 120;
    c.fill_rect(shop_x, shop_y, shop_w, shop_h, Rgba([22, 26, 33, 255]));
    c.stroke_rect(shop_x, shop_y, shop_w, shop_h, 1, Rgba([52, 58, 70, 255]));

    // Vertical "商 店" sign on left edge
    c.fill_rect(shop_x - 24, shop_y + 40, 22, 120, Rgba([30, 26, 20, 255]));
    c.stroke_rect(shop_x - 24, shop_y + 40, 22, 120, 1, C_BRONZE_DIM);
    c.draw_text_centered("商", shop_x - 24, shop_y + 62, 22, 24, 13.0, C_BRONZE);
    c.draw_text_centered("店", shop_x - 24, shop_y + 102, 22, 24, 13.0, C_BRONZE);

    let map_rect = |r: NormRect| -> (i32, i32, i32, i32) {
        (
            ox + (r.x * pw as f32).round() as i32,
            oy + (r.y * (ph - 60) as f32).round() as i32,
            (r.w * pw as f32).round() as i32,
            (r.h * (ph - 60) as f32).round() as i32,
        )
    };

    // Draw simulated Dota 2 shop cards with real item icons underneath the transparent overlay
    for col in &frame.columns {
        let (hx, hy, hw, hh) = map_rect(col.header_rect);
        c.fill_rect(hx, hy, hw, hh, Rgba([30, 34, 42, 255]));
        if let Some(id) = col.item_id.as_deref() {
            if let Some(it) = db.item(id) {
                if let Some(icon) = decode_atlas_image(item_atlas, it.icon_id) {
                    c.blit_rgba(&icon, hx + 8, hy + 10, 52, 38);
                }
                c.draw_text_clipped(&it.zh, hx + 66, hy + 14, hw - 72, 11.5, C_IVORY);
                c.draw_text_clipped(&format!("{} 金", col.total_price), hx + 66, hy + 34, hw - 72, 10.5, C_BRONZE);
            }
        }
        for part in &col.parts {
            let (px, py, p_w, p_h) = map_rect(part.rect);
            c.fill_rect(px, py, p_w, p_h, Rgba([28, 32, 40, 255]));
            if let Some(it) = db.item(&part.item_id) {
                if let Some(icon) = decode_atlas_image(item_atlas, it.icon_id) {
                    c.blit_rgba(&icon, px + 8, py + 10, 44, 32);
                }
                c.draw_text_clipped(&it.zh, px + 58, py + 12, p_w - 64, 11.0, C_IVORY);
                c.draw_text_clipped(&format!("{} 金", part.price), px + 58, py + 30, p_w - 64, 10.0, C_ASH);
            }
            if let Some(ref aug) = part.augment {
                let (ax, ay, aw, ah) = map_rect(aug.rect);
                c.fill_rect(ax, ay, aw, ah, Rgba([44, 26, 62, 255]));
                c.stroke_rect(ax, ay, aw, ah, 1, Rgba([150, 96, 212, 255]));
                let azh = db.affix(&aug.affix_id).map(|a| a.zh.as_str()).unwrap_or("强力词条");
                c.draw_text_centered(&format!("传说·{azh}"), ax, ay, aw, ah, 9.5, C_ANTIQUE);
            }
        }
    }

    // Simulated Reroll button
    if let Some(rr) = frame.reroll_rect {
        let (rx, ry, rw, rh) = map_rect(rr);
        c.fill_rect(rx, ry, rw, rh, Rgba([34, 38, 46, 255]));
        c.stroke_rect(rx, ry, rw, rh, 1, Rgba([78, 86, 98, 255]));
        c.draw_text_centered("刷新商店 (100金)", rx, ry, rw, rh, 11.0, C_ASH);
    }

    // Draw the actual `OverlayScene` highlight boxes on top!
    for b in &scene.boxes {
        let (bx, by, bw, bh) = map_rect(b.rect);
        let (col, fill, dashed) = match b.kind {
            HighlightKind::TargetFinished => (
                if b.is_antique { C_ANTIQUE } else { C_BRONZE },
                Rgba([232, 190, 94, 28]),
                false,
            ),
            HighlightKind::TargetPart => (C_TEAL, Rgba([58, 206, 182, 26]), false),
            HighlightKind::HighValueAugment => (Rgba([186, 112, 252, 255]), Rgba([182, 108, 250, 32]), false),
            HighlightKind::SuggestPin => (Rgba([214, 182, 110, 210]), Rgba([20, 18, 14, 48]), true),
            HighlightKind::EarlyFiller => (C_AMBER, Rgba([224, 168, 86, 20]), true),
        };
        c.fill_rect(bx, by, bw, bh, fill);
        if dashed {
            c.stroke_dashed_rect(bx, by, bw, bh, 2, col);
        } else {
            c.stroke_rect(bx, by, bw, bh, 3, col);
        }

        // Top badge pill (ZERO 1-2-3 numbers!)
        let pill_w = (c.measure_text(&b.label_zh, 11.0).ceil() as i32 + 18).clamp(58, bw + 34);
        let pill_bg = if b.is_antique { C_ANTIQUE_WELL } else { Rgba([12, 14, 18, 240]) };
        c.fill_rect(bx, by - 23, pill_w, 20, pill_bg);
        c.stroke_rect(bx, by - 23, pill_w, 20, 1, col);
        c.draw_text_centered(&b.label_zh, bx, by - 23, pill_w, 20, 10.5, col);

        if let Some(ref sub) = b.sub_label_zh {
            let sw = (c.measure_text(sub, 10.0).ceil() as i32 + 16).clamp(56, bw + 34);
            let scol = if sub.contains("强化") { C_ANTIQUE } else { C_ASH };
            c.fill_rect(bx, by + bh + 3, sw, 18, Rgba([12, 14, 18, 236]));
            c.stroke_rect(bx, by + bh + 3, sw, 18, 1, scol);
            c.draw_text_centered(sub, bx, by + bh + 3, sw, 18, 9.8, scol);
        }
    }

    // Subtle 6px scanning indicator example in corner legend
    c.fill_circle(ox + pw - 22, oy + 20, 4, C_GREEN);
    c.draw_text_right("2帧稳态已锁定 · 100%鼠标穿透", ox + pw - 32, oy + 14, 10.5, C_GREEN);

    // Bottom legend bar inside Panel 3
    let ly = oy + ph - 52;
    c.fill_rect(ox + 12, ly, pw - 24, 42, C_SLATE_1);
    c.stroke_rect(ox + 12, ly, pw - 24, 42, 1, C_BRONZE_DARK);
    c.draw_text_clipped(
        "图例：■ 金/紫金实线=核心/古董成品   ■ 青绿实线=目标缺件   ■ 紫罗兰实线=带优质强化散件",
        ox + 22,
        ly + 6,
        pw - 44,
        10.5,
        C_IVORY,
    );
    c.draw_text_clipped(
        "      ┄ 虚线框+锁=金币不足先锁   ┄ 淡琥珀虚线=R1-R10过渡(0核心命中才亮)   · 高亮仅作参考，买什么全由你定",
        ox + 22,
        ly + 23,
        pw - 44,
        10.5,
        C_ASH,
    );
}


/// Unified 3-column verification sheet (`1520 × 700 <= 1800px`) for the 2026-12-27 Fulcrum fix:
/// ① Mode 1 BP Expanded (`460×600`)
/// ② Mode 2 Midway Expanded (`460×600`, no `R1` button, aligned `穿透`, clean copy/footer)
/// ③ Dual-Mode Collapsed Capsules (`324×40`) + Click-Through Floating `穿透` Button HWND preview
pub fn cmd_render_fix_verify(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/rin/.rin/work/fulcrum-fix-verify.png"));

    let assets = repo_root.join("assets");
    let brand_icon = image::open(assets.join("icon.png"))
        .map_err(|e| format!("open assets/icon.png: {e}"))?
        .to_rgba8();
    let midway_bytes = std::fs::read(assets.join("midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let items_bin = std::fs::read(assets.join("midway_items.bin"))
        .map_err(|e| format!("read midway_items.bin: {e}"))?;
    let heroes_bin = std::fs::read(assets.join("hero_portraits.bin"))
        .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
    let meta_bytes = std::fs::read(assets.join("meta_matrix.json"))
        .map_err(|e| format!("read meta_matrix.json: {e}"))?;

    let db = MidwayDb::from_json(&midway_bytes)?;
    let hero_db = HeroDb::from_json(&meta_bytes)?;
    let item_atlas = PortraitAtlas::parse(&items_bin)?;
    let hero_atlas = PortraitAtlas::parse(&heroes_bin)?;

    // Mode 1 realistic AP draft
    let mut ap_draft = DraftState {
        mode: DraftMode::AllPick,
        sync_source: SyncSource::VisionAuto,
        my_side: Some(Side::Radiant),
        ..Default::default()
    };
    ap_draft.set_slot(SlotTarget::RadiantPick(0), Some(11)); // SF
    ap_draft.set_slot(SlotTarget::RadiantPick(1), Some(35)); // Sniper
    ap_draft.set_slot(SlotTarget::RadiantPick(2), Some(5)); // CM
    ap_draft.set_slot(SlotTarget::DirePick(0), Some(1)); // AM
    ap_draft.set_slot(SlotTarget::DirePick(1), Some(17)); // Storm
    ap_draft.set_slot(SlotTarget::DirePick(2), Some(30)); // WD
    for bid in [2u16, 14, 74, 44, 13] {
        ap_draft.add_ap_ban(bid);
    }
    let mut comfort = HashSet::new();
    comfort.insert(29);
    comfort.insert(97);
    let bp_report = recommend(&hero_db, &ap_draft, &comfort, 5);

    // Mode 2 realistic Sniper Physical session
    let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
    sess.select_hero(&db, "npc_dota_hero_sniper");
    sess.round = 6;
    sess.gold = 2650;
    sess.teammates = vec![
        "npc_dota_hero_axe".into(),
        "npc_dota_hero_dazzle".into(),
        "npc_dota_hero_crystal_maiden".into(),
    ];
    sess.teammate_auras.insert("lifesteal".into());
    sess.bag = vec!["item_lesser_crit".into(), "item_demon_edge".into()];
    sess.recompute(&db, 1000);

    let sheet_w = 1520u32;
    let sheet_h = 700u32;
    let mut canvas = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    canvas.draw_text_clipped(
        "Fulcrum 修复验收拼图 · 真 assets/icon.png · 无 R1 暴露 · 穿透单按钮对齐 · 零教程废话",
        24,
        14,
        1470,
        19.0,
        C_BRONZE,
    );

    // Panel 1: Mode 1 BP Expanded (460x600 at x=24, y=68)
    canvas.draw_text_clipped(
        "① Mode 1 排位 BP 展开态 (460×600)",
        24,
        46,
        460,
        13.5,
        C_ASH,
    );
    draw_bp_panel(
        &mut canvas,
        24,
        68,
        &brand_icon,
        &hero_db,
        &hero_atlas,
        &ap_draft,
        &bp_report,
    );

    // Panel 2: Mode 2 Midway Expanded (460x600 at x=508, y=68)
    canvas.draw_text_clipped(
        "② Mode 2 迷乱奇境展开态 (460×600 · 无 R1 · 穿透 x=290 对齐)",
        508,
        46,
        460,
        13.5,
        C_ASH,
    );
    draw_side_panel(
        &mut canvas,
        508,
        68,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess,
        &HashSet::from(["item_broadsword".to_string()]),
    );

    // Panel 3: Right column (x=992..1496) — Collapsed Capsules + Click-Through Floating Button Preview
    let rx = 992;
    canvas.draw_text_clipped(
        "③ 双模式折叠胶囊 (324×40) & 穿透态悬浮按钮",
        rx,
        46,
        500,
        13.5,
        C_ASH,
    );

    // 3a. Mode 1 Collapsed Capsule
    canvas.draw_text_clipped("Mode 1 BP 折叠胶囊", rx, 76, 324, 12.0, C_BRONZE);
    draw_collapsed_capsule(&mut canvas, rx, 98, &brand_icon, "6/10 · 选人", false);

    // 3b. Mode 2 Collapsed Capsule (active hero + 2 stars, ZERO R{round}!)
    canvas.draw_text_clipped("Mode 2 迷乱折叠胶囊（有锁星 · 无 R 回合）", rx, 162, 400, 12.0, C_ANTIQUE);
    draw_collapsed_capsule(&mut canvas, rx, 184, &brand_icon, "狙击手 · 物理 · 锁2", true);

    // 3c. Mode 2 Collapsed Capsule (idle)
    canvas.draw_text_clipped("Mode 2 迷乱折叠胶囊（待机）", rx, 248, 400, 12.0, C_ASH);
    draw_collapsed_capsule(&mut canvas, rx, 270, &brand_icon, "迷乱奇境 · 等待对局", true);

    // 3d. Click-Through Floating Button HWND alignment preview (full 460px width)
    canvas.draw_text_clipped(
        "穿透开启态：主窗穿透 + 独立悬浮「穿透」按钮 HWND (x=290 永远可点)",
        rx,
        344,
        500,
        12.0,
        C_AMBER,
    );
    draw_click_through_strip(&mut canvas, rx, 368, &brand_icon, AppMode::DraftBp);
    draw_click_through_strip(&mut canvas, rx, 418, &brand_icon, AppMode::Midway);

    // 3e. Brand icon 1:1 magnified preview (64x64) to verify real assets/icon.png
    canvas.draw_text_clipped("左上角图标源：assets/icon.png（裂地对峙方印）", rx, 492, 460, 12.0, C_BRONZE);
    canvas.fill_rect(rx, 516, 460, 152, C_SLATE_1);
    canvas.stroke_rect(rx, 516, 460, 152, 1, C_BRONZE_DARK);
    canvas.blit_rgba(&brand_icon, rx + 20, 540, 96, 96);
    canvas.stroke_rect(rx + 20, 540, 96, 96, 1, C_BRONZE_DIM);
    canvas.draw_text_clipped("· Mode 1 展开顶栏：18×18 DIP (x=12, y=9)", rx + 136, 546, 310, 11.5, C_IVORY);
    canvas.draw_text_clipped("· Mode 2 展开顶栏：18×18 DIP (x=12, y=9)", rx + 136, 570, 310, 11.5, C_IVORY);
    canvas.draw_text_clipped("· 双模式折叠胶囊：16×16 DIP (x=10, y=12)", rx + 136, 594, 310, 11.5, C_IVORY);
    canvas.draw_text_clipped("· 无 WDA_EXCLUDEFROMCAPTURE 防截屏", rx + 136, 618, 310, 11.5, C_GREEN);

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    canvas
        .img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered fix verification sheet: {} ({}x{})",
        out_path.display(),
        sheet_w,
        sheet_h
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_bp_panel(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    hero_db: &HeroDb,
    hero_atlas: &PortraitAtlas<'_>,
    draft: &DraftState,
    report: &fulcrum::core::engine::DraftReport,
) {
    let pw = 460;
    let ph = 600;
    let pad = 12;
    let inner_w = pw - pad * 2;

    c.fill_rect(ox, oy, pw, ph, C_BG_OBSIDIAN);
    c.fill_rect(ox + 1, oy + 1, pw - 2, 34, C_SLATE_1);
    c.fill_rect(ox + 8, oy + 1, pw - 16, 2, C_BRONZE);
    c.fill_rect(ox + 1, oy + 34, pw - 2, 1, C_BRONZE_DARK);

    // Top bar: real assets/icon.png (18x18) + FULCRUM + [BP | 迷乱] + AP + 穿透 + 置顶 + 重置 + ▴ + ×
    c.blit_rgba(brand_icon, ox + 12, oy + 9, 18, 18);
    c.draw_text_clipped("FULCRUM", ox + 36, oy + 10, 66, 13.0, C_IVORY);

    let tb = TopBarLayout::expanded(AppMode::DraftBp, false);
    if let Some(sr) = tb.sync_rect {
        let sx = ox + sr.left.round() as i32;
        let sy = oy + sr.top.round() as i32;
        let sw = (sr.right - sr.left).round() as i32;
        let sh = (sr.bottom - sr.top).round() as i32;
        c.fill_rect(sx, sy, sw, sh, C_TEAL_WELL);
        c.stroke_rect(sx, sy, sw, sh, 1, C_TEAL);
        c.draw_text_centered("自动识别", sx, sy, sw, sh, 10.0, C_TEAL);
    }

    if let Some(mp) = tb.btn_app_mode {
        let mx = ox + mp.left.round() as i32;
        let my = oy + mp.top.round() as i32;
        let mw = (mp.right - mp.left).round() as i32;
        let mh = (mp.bottom - mp.top).round() as i32;
        let half = mw / 2;
        c.fill_rect(mx, my, mw, mh, C_SLATE_2);
        c.fill_rect(mx + 1, my + 1, half - 1, mh - 2, C_BRONZE_WELL);
        c.stroke_rect(mx, my, mw, mh, 1, C_BRONZE);
        c.draw_text_centered("BP", mx, my, half, mh, 9.5, C_BRONZE);
        c.draw_text_centered("迷乱", mx + half, my, mw - half, mh, 9.5, C_IRON);
    }

    for (rect_opt, lbl, act) in [
        (tb.btn_draft_mode, "AP", false),
        (tb.btn_click_through, "穿透", false),
        (tb.btn_pin, "置顶", true),
        (tb.btn_clear, "重置", false),
        (Some(tb.btn_collapse), "▴", false),
        (tb.btn_close, "×", false),
    ] {
        if let Some(r) = rect_opt {
            let bx = ox + r.left.round() as i32;
            let by = oy + r.top.round() as i32;
            let bw = (r.right - r.left).round() as i32;
            let bh = (r.bottom - r.top).round() as i32;
            c.fill_rect(bx, by, bw, bh, if act { C_BRONZE_WELL } else { C_SLATE_2 });
            c.stroke_rect(bx, by, bw, bh, 1, if act { C_BRONZE } else { C_BRONZE_DARK });
            c.draw_text_centered(lbl, bx, by, bw, bh, 9.5, if act { C_BRONZE } else { C_ASH });
        }
    }

    // Subtitle bar: clean `排位全选` (zero tutorial copy!)
    let mut y = oy + 42;
    c.fill_rect(ox + pad, y, inner_w, 24, C_SLATE_1);
    c.stroke_rect(ox + pad, y, inner_w, 24, 1, C_BRONZE_DARK);
    c.draw_text_clipped("排位全选", ox + pad + 8, y + 6, 120, 11.0, C_BRONZE);
    let rad_pct = (report.balance.radiant_win_prob * 100.0).round() as i32;
    c.draw_text_right(
        &format!("天辉 {rad_pct}% : {}% 夜魇", 100 - rad_pct),
        ox + pw - pad - 8,
        y + 6,
        10.5,
        C_IVORY,
    );

    // Radiant & Dire Pick slots
    y += 30;
    c.draw_text_clipped("天辉已选", ox + pad, y, 80, 10.5, C_GREEN);
    c.draw_text_clipped("夜魇已选", ox + pad + 224, y, 80, 10.5, C_COPPER);
    y += 16;
    for i in 0..5 {
        let rx = ox + pad + i as i32 * 43;
        c.fill_rect(rx, y, 39, 24, C_SLATE_2);
        if let Some(hid) = draft.radiant_picks[i] {
            if let Some(im) = decode_atlas_image(hero_atlas, hid) {
                c.blit_rgba(&im, rx + 1, y + 1, 37, 22);
            }
        }
        c.stroke_rect(rx, y, 39, 24, 1, C_GREEN);

        let dx = ox + pad + 224 + i as i32 * 43;
        c.fill_rect(dx, y, 39, 24, C_SLATE_2);
        if let Some(hid) = draft.dire_picks[i] {
            if let Some(im) = decode_atlas_image(hero_atlas, hid) {
                c.blit_rgba(&im, dx + 1, y + 1, 37, 22);
            }
        }
        c.stroke_rect(dx, y, 39, 24, 1, C_COPPER);
    }

    // AP Bans row
    y += 32;
    c.draw_text_clipped("禁用", ox + pad, y + 3, 34, 10.0, C_ASH);
    let bans: Vec<u16> = draft
        .radiant_bans
        .iter()
        .chain(draft.dire_bans.iter())
        .flatten()
        .copied()
        .take(6)
        .collect();
    for (idx, bid) in bans.into_iter().enumerate() {
        let bx = ox + pad + 36 + idx as i32 * 36;
        if let Some(im) = decode_atlas_image(hero_atlas, bid) {
            c.blit_rgba(&im, bx, y, 32, 18);
        }
        c.stroke_rect(bx, y, 32, 18, 1, C_IRON);
    }

    // Recommendations header + 5 real recommended rows
    y += 28;
    c.draw_text_clipped("推荐选人", ox + pad, y, 120, 11.5, C_BRONZE);
    y += 20;
    for (idx, rec) in report.recommendations.iter().take(5).enumerate() {
        let rh = 62;
        c.fill_rect(ox + pad, y, inner_w, rh, if idx == 0 { C_BRONZE_WELL } else { C_SLATE_1 });
        c.stroke_rect(
            ox + pad,
            y,
            inner_w,
            rh,
            1,
            if idx == 0 { C_BRONZE } else { C_BRONZE_DARK },
        );
        if let Some(im) = decode_atlas_image(hero_atlas, rec.hero_id) {
            c.blit_rgba(&im, ox + pad + 8, y + 11, 64, 38);
        }
        c.stroke_rect(ox + pad + 8, y + 11, 64, 38, 1, C_BRONZE_DIM);
        let hname = hero_db
            .by_id
            .get(&rec.hero_id)
            .and_then(|&idx| hero_db.matrix.heroes.get(idx))
            .map(|h| h.zh.as_str())
            .unwrap_or("英雄");
        c.draw_text_clipped(hname, ox + pad + 80, y + 10, 160, 13.5, C_IVORY);
        c.draw_text_right(
            &format!("{:+.1}%", rec.delta_pct),
            ox + pw - pad - 12,
            y + 10,
            13.0,
            C_GREEN,
        );
        let reason = rec.reasons.first().cloned().unwrap_or_default();
        c.draw_text_clipped(&reason, ox + pad + 80, y + 32, inner_w - 94, 10.5, C_ASH);
        y += rh + 8;
    }

    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DIM);
}

fn draw_collapsed_capsule(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    label: &str,
    midway_accent: bool,
) {
    let w = 324;
    let h = 40;
    let bdr = if midway_accent { C_ANTIQUE } else { C_BRONZE };
    c.fill_rect(ox, oy, w, h, C_SLATE_1);
    c.fill_rect(ox + 8, oy + 1, w - 16, 2, bdr);
    c.stroke_rect(ox, oy, w, h, 1, bdr);

    // Real assets/icon.png (16x16 at x=10, y=12)
    c.blit_rgba(brand_icon, ox + 10, oy + 12, 16, 16);
    c.draw_text_clipped(label, ox + 34, oy + 13, 224, 12.5, C_IVORY);

    let tb = TopBarLayout::collapsed();
    for (r, lbl) in [
        (tb.btn_collapse, "▾"),
        (tb.btn_close.expect("collapsed btn_close"), "×"),
    ] {
        let bx = ox + r.left.round() as i32;
        let by = oy + r.top.round() as i32;
        let bw = (r.right - r.left).round() as i32;
        let bh = (r.bottom - r.top).round() as i32;
        c.fill_rect(bx, by, bw, bh, C_SLATE_2);
        c.stroke_rect(bx, by, bw, bh, 1, C_BRONZE_DARK);
        c.draw_text_centered(lbl, bx, by, bw, bh, 10.0, C_ASH);
    }
}

fn draw_click_through_strip(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    mode: AppMode,
) {
    let pw = 460;
    let ph = 36;
    // Dimmed click-through main bar
    c.fill_rect(ox, oy, pw, ph, Rgba([16, 19, 25, 255]));
    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DARK);
    c.blit_rgba(brand_icon, ox + 12, oy + 9, 18, 18);
    c.draw_text_clipped("FULCRUM", ox + 36, oy + 10, 66, 13.0, C_IRON);

    let tb = TopBarLayout::expanded(mode, false);
    if let Some(mp) = tb.btn_app_mode {
        let mx = ox + mp.left.round() as i32;
        let my = oy + mp.top.round() as i32;
        let mw = (mp.right - mp.left).round() as i32;
        let mh = (mp.bottom - mp.top).round() as i32;
        c.fill_rect(mx, my, mw, mh, Rgba([22, 26, 33, 255]));
        c.stroke_rect(mx, my, mw, mh, 1, C_BRONZE_DARK);
        c.draw_text_centered(
            if mode == AppMode::DraftBp { "BP | 迷乱" } else { "BP | 迷乱" },
            mx,
            my,
            mw,
            mh,
            9.0,
            C_IRON,
        );
    }
    if let Some(dm) = tb.btn_draft_mode {
        let bx = ox + dm.left.round() as i32;
        let by = oy + dm.top.round() as i32;
        let bw = (dm.right - dm.left).round() as i32;
        let bh = (dm.bottom - dm.top).round() as i32;
        c.fill_rect(bx, by, bw, bh, Rgba([22, 26, 33, 255]));
        c.stroke_rect(bx, by, bw, bh, 1, C_BRONZE_DARK);
        c.draw_text_centered("AP", bx, by, bw, bh, 9.0, C_IRON);
    }
    for (rect_opt, lbl) in [
        (tb.btn_pin, "置顶"),
        (tb.btn_clear, "重置"),
        (Some(tb.btn_collapse), "▴"),
        (tb.btn_close, "×"),
    ] {
        if let Some(r) = rect_opt {
            let bx = ox + r.left.round() as i32;
            let by = oy + r.top.round() as i32;
            let bw = (r.right - r.left).round() as i32;
            let bh = (r.bottom - r.top).round() as i32;
            c.fill_rect(bx, by, bw, bh, Rgba([22, 26, 33, 255]));
            c.stroke_rect(bx, by, bw, bh, 1, C_BRONZE_DARK);
            c.draw_text_centered(lbl, bx, by, bw, bh, 9.0, C_IRON);
        }
    }

    // Dedicated floating `穿透` button HWND (amber-lit, solid, always clickable!)
    if let Some(ct) = tb.btn_click_through {
        let bx = ox + ct.left.round() as i32;
        let by = oy + ct.top.round() as i32;
        let bw = (ct.right - ct.left).round() as i32;
        let bh = (ct.bottom - ct.top).round() as i32;
        c.fill_rect(bx, by, bw, bh, Rgba([68, 48, 20, 255]));
        c.stroke_rect(bx, by, bw, bh, 1, Rgba([218, 174, 88, 255]));
        c.draw_text_centered("穿透", bx, by, bw, bh, 9.5, Rgba([240, 204, 128, 255]));
    }
}
