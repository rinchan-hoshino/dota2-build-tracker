//! Pure-Rust offscreen visual verification sheet renderer for Fulcrum v0.2.4.
//! Uses the real baked `assets/midway_data.json`, `assets/midway_items.bin`, `assets/hero_portraits.bin`,
//! `assets/meta_matrix.json`, `assets/icon.png`, and system CJK TrueType font via `fontdue`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use fontdue::{Font, FontSettings};
use fulcrum::core::atlas::PortraitAtlas;
use fulcrum::core::engine::recommend;
use fulcrum::core::midway::data::{ItemCategory, MidwayDb};
use fulcrum::core::midway::recipe::CraftNode;
use fulcrum::core::midway::recommend::{
    format_win_points, item_matches_other_category, rounded_win_points_tenths, OtherCategory,
    RecommendedItem, RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD,
};
use fulcrum::core::midway::{search_midway_heroes, MidwaySession};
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

const C_RADIANT: Rgba<u8> = Rgba([62, 142, 99, 255]);
const C_RADIANT_WELL: Rgba<u8> = Rgba([18, 35, 27, 255]);
const C_DIRE: Rgba<u8> = Rgba([158, 50, 45, 255]);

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
    let out_path = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/rin/.rin/work/fulcrum-v024-verify.png"));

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

    // Panel (a): Mode 1 DraftBp with unified top bar + relocated [AP | CM]
    let mut draft = DraftState::default();
    draft.mode = DraftMode::AllPick;
    draft.my_side = Some(Side::Radiant);
    draft.sync_source = SyncSource::VisionAuto;
    for (slot, npc) in [
        (SlotTarget::RadiantPick(0), "npc_dota_hero_axe"),
        (SlotTarget::RadiantPick(1), "npc_dota_hero_crystal_maiden"),
        (SlotTarget::DirePick(0), "npc_dota_hero_sniper"),
        (SlotTarget::DirePick(1), "npc_dota_hero_lion"),
        (SlotTarget::RadiantBan(0), "npc_dota_hero_pudge"),
        (SlotTarget::DireBan(0), "npc_dota_hero_invoker"),
    ] {
        if let Some(hid) = hero_db.hero_id_by_npc(npc) {
            draft.set_slot(slot, Some(hid));
        }
    }
    let bp_report = recommend(&hero_db, &draft, &HashSet::new(), 5);

    // Panel (b): Mode 2 idle (`!live_match_active`), dual-column Core + Utility + expanded drawer
    let mut sess_b = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_b.select_hero(&db, "npc_dota_hero_sniper");
    if let Some(first_core) = sess_b.board.core.first().map(|r| r.item_id.clone()) {
        sess_b.expanded_items.insert(first_core);
    }

    // Panel (c): Mode 2 with 31-Hero Visual Picker Popover open (including non-blank 贝克斯)
    let mut sess_c = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_c.select_hero(&db, "npc_dota_hero_bex");

    // Panel (d): Mode 2 with expanded `▾ 其他` + 5-category bar & 2-col grid
    let mut sess_d = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_d.select_hero(&db, "npc_dota_hero_sniper");
    sess_d.show_other = true;
    sess_d.select_other_category(OtherCategory::Magic);

    // Sheet size: 996 × 1408 (strictly <= 1800px max side!)
    let sheet_w = 996u32;
    let sheet_h = 1408u32;
    let mut canvas = Canvas::new(sheet_w, sheet_h, C_BG_OUTER)?;

    canvas.draw_text_clipped(
        "Fulcrum v0.2.4 Visual Verification · Unified Chrome · 460×600 Dual-Column · 31-Hero Picker",
        24,
        14,
        948,
        17.0,
        C_BRONZE,
    );

    // Row 1: (a) Mode 1 + (b) Mode 2 Dual-Column + Drawer (Idle Honest Pricing)
    canvas.draw_text_clipped(
        "(a) Mode 1 · Unified Top Bar + Relocated [AP | CM]",
        24,
        42,
        460,
        12.5,
        C_ASH,
    );
    draw_mode1_panel(&mut canvas, 24, 62, &brand_icon, &hero_db, &hero_atlas, &draft, &bp_report);

    canvas.draw_text_clipped(
        "(b) Mode 2 · Dual-Column + Expanded Drawer (Idle True Cost)",
        512,
        42,
        460,
        12.5,
        C_ASH,
    );
    draw_mode2_panel(
        &mut canvas,
        512,
        62,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess_b,
        false,
        false,
    );

    // Row 2: (c) Mode 2 with 31-Hero Picker Popover + (d) Mode 2 Expanded `▾ 其他`
    canvas.draw_text_clipped(
        "(c) Mode 2 · 31-Hero Visual Picker Popover (Bex Monogram)",
        24,
        678,
        460,
        12.5,
        C_ASH,
    );
    draw_mode2_panel(
        &mut canvas,
        24,
        698,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess_c,
        true,
        false,
    );

    canvas.draw_text_clipped(
        "(d) Mode 2 · Expanded `其他` + 5-Category Bar & 2-Col Grid",
        512,
        678,
        460,
        12.5,
        C_ASH,
    );
    draw_mode2_panel(
        &mut canvas,
        512,
        698,
        &brand_icon,
        &db,
        &hero_db,
        &item_atlas,
        &hero_atlas,
        &sess_d,
        false,
        true,
    );

    // Row 3: (e) Unified Collapsed Capsules (Mode 1 & Mode 2)
    canvas.draw_text_clipped(
        "(e) Unified Collapsed Capsules (324×40 DIP · Identical Chrome)",
        24,
        1314,
        948,
        12.5,
        C_ASH,
    );
    draw_collapsed_capsule(&mut canvas, 24, 1338, &brand_icon, C_BRONZE, "4/10 · 选人");
    draw_collapsed_capsule(&mut canvas, 512, 1338, &brand_icon, C_IRON, "狙击手 · 物理");

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    canvas
        .img
        .save(&out_path)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Rendered v0.2.4 verification sheet: {} ({}x{})",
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
        (tb.btn_clear, "重置", false),
        (Some(tb.btn_collapse), "▴", false),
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
fn draw_mode1_panel(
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
    draw_unified_top_bar(
        c,
        ox,
        oy,
        brand_icon,
        AppMode::DraftBp,
        "自动识别",
        C_BRONZE,
        C_BRONZE_WELL,
        C_BRONZE_DIM,
    );

    // Subheader with relocated [AP | CM] directly next to `排位全选`
    let meta_y = oy + 40;
    c.fill_rect(ox + pad, meta_y, 60, 18, C_SLATE_1);
    c.stroke_rect(ox + pad, meta_y, 60, 18, 1, C_BRONZE_DARK);
    c.draw_text_centered("排位全选", ox + pad, meta_y, 60, 18, 9.5, C_ASH);
    draw_segmented_bar(c, ox + 76, meta_y, 64, 18, &["AP", "CM"], 0, 9.2);

    c.fill_rect(ox + pw - pad - 86, meta_y, 86, 18, C_RADIANT_WELL);
    c.stroke_rect(ox + pw - pad - 86, meta_y, 86, 18, 1, C_RADIANT);
    c.draw_text_centered("己方 · 天辉", ox + pw - pad - 86, meta_y, 86, 18, 9.5, C_WIN_POS);

    // Win-rate balance bar
    let bal_y = oy + 62;
    c.fill_rect(ox + pad, bal_y, inner_w, 22, C_SLATE_1);
    c.stroke_rect(ox + pad, bal_y, inner_w, 22, 1, C_BRONZE_DARK);
    let rad_p = (report.balance.radiant_win_prob * 100.0).clamp(5.0, 95.0);
    c.draw_text_clipped(&format!("天辉 {rad_p:.1}%"), ox + pad + 8, bal_y + 5, 80, 11.0, C_WIN_POS);
    c.draw_text_right(
        &format!("{:.1}% 夜魇", 100.0 - rad_p),
        ox + pw - pad - 8,
        bal_y + 5,
        11.0,
        C_WIN_NEG,
    );
    let bar_x = ox + pad + 92;
    let bar_w = inner_w - 184;
    let split = ((bar_w as f64) * (rad_p / 100.0)).round() as i32;
    c.fill_rect(bar_x, bal_y + 9, split.max(4), 5, C_RADIANT);
    c.fill_rect(bar_x + split, bal_y + 9, (bar_w - split).max(4), 5, C_DIRE);

    // Picks
    let mut y = oy + 92;
    for (row_idx, picks, col) in [
        (0, &draft.radiant_picks, C_RADIANT),
        (1, &draft.dire_picks, C_DIRE),
    ] {
        let ry = y + row_idx * 42;
        for i in 0..5 {
            let sx = ox + pad + i as i32 * 88;
            c.fill_rect(sx, ry, 83, 36, C_SLATE_1);
            if let Some(hid) = picks[i] {
                if let Some(im) = decode_atlas_image(hero_atlas, hid) {
                    c.blit_rgba(&im, sx + 1, ry + 1, 81, 34);
                }
            }
            c.stroke_rect(sx, ry, 83, 36, 1, col);
        }
    }

    // Recommendations
    y = oy + 186;
    c.draw_text_clipped("推荐选人", ox + pad, y, 120, 11.0, C_BRONZE);
    y += 20;
    for (idx, rec) in report.recommendations.iter().take(5).enumerate() {
        let rh = 64;
        c.fill_rect(ox + pad, y, inner_w, rh, if idx == 0 { C_BRONZE_WELL } else { C_SLATE_1 });
        c.stroke_rect(ox + pad, y, inner_w, rh, 1, if idx == 0 { C_BRONZE } else { C_BRONZE_DARK });
        if let Some(im) = decode_atlas_image(hero_atlas, rec.hero_id) {
            c.blit_rgba(&im, ox + pad + 8, y + 12, 68, 38);
        }
        c.stroke_rect(ox + pad + 8, y + 12, 68, 38, 1, C_BRONZE_DIM);
        let hname = hero_db
            .by_id
            .get(&rec.hero_id)
            .and_then(|&i| hero_db.matrix.heroes.get(i))
            .map(|h| h.zh.as_str())
            .unwrap_or("英雄");
        c.draw_text_clipped(hname, ox + pad + 84, y + 12, 170, 13.0, C_IVORY);
        c.draw_text_right(&format!("{:+.1}%", rec.delta_pct), ox + pw - pad - 10, y + 12, 12.5, C_WIN_POS);
        let reason = rec.reasons.first().cloned().unwrap_or_default();
        c.draw_text_clipped(&reason, ox + pad + 84, y + 34, inner_w - 96, 10.2, C_ASH);
        y += rh + 6;
    }

    // Footer
    c.fill_rect(ox + 8, oy + 576, pw - 16, 1, C_BRONZE_DARK);
    c.draw_text_clipped("OpenDota 高分局统计", ox + pad, oy + 581, 200, 9.8, C_IRON);
    c.stroke_rect(ox, oy, pw, ph, 1, C_BRONZE_DARK);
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

    // Archetype strip (`y = 78..100`) + `[过渡]`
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
    let seg_w = ((avail.len() as i32) * 58).clamp(58, 352);
    draw_segmented_bar(c, ox + 40, oy + 78, seg_w, 22, &label_refs, act_idx, 9.6);
    c.fill_rect(ox + 402, oy + 78, 42, 22, if sess.early_fill_enabled { C_BRONZE_WELL } else { C_SLATE_2 });
    c.stroke_rect(ox + 402, oy + 78, 42, 22, 1, if sess.early_fill_enabled { C_AMBER } else { C_BRONZE_DARK });
    c.draw_text_centered("过渡", ox + 402, oy + 78, 42, 22, 9.4, if sess.early_fill_enabled { C_AMBER } else { C_ASH });

    c.draw_text_clipped(&sess.archetype_rec.reason_zh, ox + pad, oy + 104, 432, 9.5, C_ASH);

    // Viewport (`y = 120..574`)
    let vp_top = oy + 120;
    let vp_bot = oy + 574;
    let mut cy = vp_top;

    if !scroll_to_other {
        c.draw_text_clipped("核心装", ox + 12, cy, 212, 10.0, C_BRONZE);
        c.draw_text_clipped("功能装", ox + 232, cy, 212, 10.0, C_TEAL);
        cy += 20;

        let rows = sess.board.core.len().max(sess.board.utility.len());
        for i in 0..rows {
            if cy + 46 > vp_bot {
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
            cy += 50;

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
    let h = 46;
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
        c.blit_rgba(&im, x + 6, y + 9, 28, 28);
    } else {
        c.fill_rect(x + 6, y + 9, 28, 28, C_SLATE_2);
    }
    c.stroke_rect(x + 6, y + 9, 28, 28, 1, if is_ant { C_ANTIQUE } else { C_BRONZE_DIM });

    let nm = truncate_chars(&rec.zh, if is_ant { 6 } else { 8 });
    c.draw_text_clipped(&nm, x + 40, y + 7, if is_ant { 122 } else { 144 }, 11.2, C_IVORY);

    if is_ant {
        c.fill_rect(x + w - 40, y + 7, 16, 14, C_ANTIQUE_WELL);
        c.stroke_rect(x + w - 40, y + 7, 16, 14, 1, C_ANTIQUE);
        c.draw_text_centered("古", x + w - 40, y + 7, 16, 14, 9.0, C_ANTIQUE);
    }

    c.draw_text_centered(
        if rec.starred { "★" } else { "☆" },
        x + w - 22,
        y + 4,
        20,
        22,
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
    c.draw_text_clipped(&wp_lbl, x + 40, y + 26, 44, 10.0, wp_col);

    if !rec.in_native_pool {
        c.fill_rect(x + 84, y + 26, 24, 13, C_SLATE_2);
        c.stroke_rect(x + 84, y + 26, 24, 13, 1, C_BRONZE_DARK);
        c.draw_text_centered("他池", x + 84, y + 26, 24, 13, 8.5, C_IRON);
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
    c.draw_text_right(&price_lbl, x + w - 6, y + 26, 9.8, price_col);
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
                c.blit_rgba(&im, tx, row_y + 2, 20, 14);
            }
            tx += 24;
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

fn draw_collapsed_capsule(
    c: &mut Canvas,
    ox: i32,
    oy: i32,
    brand_icon: &RgbaImage,
    dot_col: Rgba<u8>,
    label: &str,
) {
    let w = 324;
    let h = 40;
    c.fill_rect(ox, oy, w, h, C_BG_OBSIDIAN);
    c.stroke_rect(ox, oy, w, h, 1, C_BRONZE);
    c.blit_rgba(brand_icon, ox + 10, oy + 12, 16, 16);
    c.fill_rect(ox + 32, oy + 17, 5, 5, dot_col);
    c.draw_text_clipped(label, ox + 42, oy + 14, 218, 11.0, C_IVORY);

    let tb = TopBarLayout::collapsed();
    for (r, lbl, fg) in [
        (tb.btn_collapse, "▾", C_BRONZE),
        (tb.btn_close.expect("btn_close"), "×", C_ASH),
    ] {
        let bx = ox + r.left.round() as i32;
        let by = oy + r.top.round() as i32;
        let bw = r.width().round() as i32;
        let bh = r.height().round() as i32;
        c.draw_text_centered(lbl, bx, by, bw, bh, 10.5, fg);
    }
}
