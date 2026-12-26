//! Pure-Rust offscreen 4-state Mode 2 v2.0 UI verification grid & 4K overlay alignment renderer (`G-V2-6`).
//! Zero Python, zero external tools: renders real `assets/hero_portraits.bin` + `assets/rpg_icons.bin`,
//! executes real `shop_board_layout` + `segment_column_components` + `solve_shop_v2` + `solve_trio`,
//! and outputs:
//! 1. `/Users/rin/.rin/work/fulcrum/rpg_v2_ui_verify_grid.png` (width <= 1800px)
//! 2. `/Users/rin/.rin/work/fulcrum/rpg_v2_overlay_verify.png` (width <= 1800px)

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use fulcrum::core::atlas::PortraitAtlas;
use fulcrum::core::rpg::catalog::{BuildSlotProgress, RpgCatalogDb, SlotBuildStage};
use fulcrum::core::rpg::hero_pick::recommend_rpg_heroes;
use fulcrum::core::rpg::shop_solver::{
    solve_shop_v2, solve_trio, AffixPolarity, AffixRarity, LiveActionKind, OverlayBadge,
    OverlayBadgeStyle, ShopAugmentObs, ShopBoardObservation, ShopColumnObs, ShopComponentObs,
    ShopExtraLifeObs, ShopFlashDealObs, ShopRerollObs, ShopSolveV2Result, TrioCardKind,
    TrioCardObservation, TrioRank, ICON_ID_AUGMENT_BADGE, ICON_ID_LIFE_BADGE,
    ICON_ID_REROLL_BADGE,
};
use fulcrum::core::rpg::tracker::BuildTracker;
use fulcrum::core::rpg::vision_layout::{
    detect_discount_badge, detect_polarity_band, segment_column_components, shop_board_layout,
    trio_popup_layout,
};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

const BG_BACKDROP: Rgba<u8> = Rgba([9, 11, 14, 255]);
const BG_OBSIDIAN: Rgba<u8> = Rgba([11, 13, 16, 255]);
const BG_SLATE_1: Rgba<u8> = Rgba([19, 22, 28, 255]);
const BG_SLATE_2: Rgba<u8> = Rgba([27, 31, 39, 255]);
const BG_EMPTY: Rgba<u8> = Rgba([15, 18, 24, 255]);

const BRONZE_GOLD: Rgba<u8> = Rgba([184, 151, 88, 255]);
const BRONZE_DIM: Rgba<u8> = Rgba([111, 90, 53, 255]);
const BRONZE_DARK: Rgba<u8> = Rgba([59, 49, 32, 255]);
const BRONZE_WELL: Rgba<u8> = Rgba([34, 29, 20, 255]);

const RADIANT: Rgba<u8> = Rgba([62, 142, 99, 255]);
const RADIANT_HALF: Rgba<u8> = Rgba([44, 96, 68, 255]);
const RADIANT_WELL: Rgba<u8> = Rgba([18, 35, 27, 255]);

const DIRE: Rgba<u8> = Rgba([158, 50, 45, 255]);
const DIRE_WELL: Rgba<u8> = Rgba([36, 18, 19, 255]);

const TEXT_IVORY: Rgba<u8> = Rgba([230, 223, 209, 255]);
const TEXT_ASH: Rgba<u8> = Rgba([156, 150, 137, 255]);
const TEXT_IRON: Rgba<u8> = Rgba([100, 97, 91, 255]);
const WIN_POS: Rgba<u8> = Rgba([78, 168, 116, 255]);
const WIN_NEG: Rgba<u8> = Rgba([196, 85, 78, 255]);

// 《迷乱奇境》 Dark-Theatre Velvet, Burgundy & Weathered-Brass Palette (live-sampled)
const VELVET_BG: Rgba<u8> = Rgba([24, 17, 28, 255]); // #18111C
const VELVET_CARD_1: Rgba<u8> = Rgba([30, 22, 36, 255]); // #1E1624
const VELVET_CARD_2: Rgba<u8> = Rgba([33, 23, 40, 255]); // #211728
const VELVET_EMPTY: Rgba<u8> = Rgba([20, 14, 24, 255]); // #140E18
const BURGUNDY_DRAPE: Rgba<u8> = Rgba([61, 24, 36, 255]); // #3D1824
const BURGUNDY_BORDER: Rgba<u8> = Rgba([110, 41, 61, 255]); // #6E293D
const BRASS_GOLD: Rgba<u8> = Rgba([200, 161, 90, 255]); // #C8A15A
const BRASS_DIM: Rgba<u8> = Rgba([138, 108, 60, 255]); // #8A6C3C
const BRASS_DARK: Rgba<u8> = Rgba([76, 58, 34, 255]); // #4C3A22
const BRASS_WELL: Rgba<u8> = Rgba([44, 33, 21, 255]); // #2C2115
const EMERALD_FILL: Rgba<u8> = Rgba([45, 107, 55, 255]); // #2D6B37
const EMERALD_BORDER: Rgba<u8> = Rgba([62, 142, 73, 255]); // #3E8E49
const EMERALD_FG: Rgba<u8> = Rgba([140, 224, 151, 255]);
const AUG_PURPLE_WELL: Rgba<u8> = Rgba([43, 27, 61, 255]); // #2B1B3D
const AUG_PURPLE_BORDER: Rgba<u8> = Rgba([155, 107, 209, 255]);
const ELDRITCH_FILL: Rgba<u8> = Rgba([110, 26, 34, 255]); // #6E1A22
const ELDRITCH_BORDER: Rgba<u8> = Rgba([155, 34, 42, 255]); // #9B222A
const ELDRITCH_FG: Rgba<u8> = Rgba([242, 160, 155, 255]);
const PARCHMENT_IVORY: Rgba<u8> = Rgba([239, 230, 210, 255]); // #EFE6D2
const WARM_ASH: Rgba<u8> = Rgba([180, 168, 148, 255]); // #B4A894
const WARM_IRON: Rgba<u8> = Rgba([126, 115, 104, 255]);

fn with_alpha_u8(col: Rgba<u8>, alpha: f32) -> Rgba<u8> {
    Rgba([
        col[0],
        col[1],
        col[2],
        ((col[3] as f32) * alpha.clamp(0.0, 1.0)).round() as u8,
    ])
}

struct Assets {
    font: FontArc,
    portraits: HashMap<u16, RgbaImage>,
    rpg_icons: HashMap<u16, RgbaImage>,
}

impl Assets {
    fn load(root: &Path) -> Result<Self, String> {
        let font_candidates = [
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/Library/Fonts/Arial Unicode.ttf",
            "C:\\Windows\\Fonts\\msyh.ttc",
        ];
        let mut font = None;
        for path in font_candidates {
            if let Ok(bytes) = fs::read(path) {
                if let Ok(f) = FontArc::try_from_vec(bytes) {
                    font = Some(f);
                    break;
                }
            }
        }
        let font = font.ok_or("No CJK TTF font found for offscreen verification rendering")?;

        let portrait_bytes = fs::read(root.join("assets").join("hero_portraits.bin"))
            .map_err(|e| format!("read hero_portraits.bin: {e}"))?;
        let p_atlas = PortraitAtlas::parse(&portrait_bytes)?;
        let mut portraits = HashMap::new();
        for (id, blob) in p_atlas.entries() {
            if let Ok(img) = image::load_from_memory(blob) {
                portraits.insert(id, img.to_rgba8());
            }
        }

        let icon_bytes = fs::read(root.join("assets").join("rpg_icons.bin"))
            .map_err(|e| format!("read rpg_icons.bin: {e}"))?;
        let i_atlas = PortraitAtlas::parse(&icon_bytes)?;
        let mut rpg_icons = HashMap::new();
        for (id, blob) in i_atlas.entries() {
            if let Ok(img) = image::load_from_memory(blob) {
                rpg_icons.insert(id, img.to_rgba8());
            }
        }

        Ok(Self {
            font,
            portraits,
            rpg_icons,
        })
    }
}

fn blend_px(img: &mut RgbaImage, x: i32, y: i32, col: Rgba<u8>, alpha_mul: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let a = ((col[3] as f32 / 255.0) * alpha_mul).clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let dst = img.get_pixel_mut(x as u32, y as u32);
    let inv = 1.0 - a;
    dst[0] = (col[0] as f32 * a + dst[0] as f32 * inv).round() as u8;
    dst[1] = (col[1] as f32 * a + dst[1] as f32 * inv).round() as u8;
    dst[2] = (col[2] as f32 * a + dst[2] as f32 * inv).round() as u8;
    dst[3] = 255;
}

fn fill_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: Rgba<u8>) {
    for yy in y..(y + h) {
        for xx in x..(x + w) {
            blend_px(img, xx, yy, col, 1.0);
        }
    }
}

fn stroke_rect(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, col: Rgba<u8>, t: i32) {
    if w <= 0 || h <= 0 {
        return;
    }
    fill_rect(img, x, y, w, t, col);
    fill_rect(img, x, y + h - t, w, t, col);
    fill_rect(img, x, y, t, h, col);
    fill_rect(img, x + w - t, y, t, h, col);
}

fn fill_chamfer(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, cut: i32, col: Rgba<u8>) {
    for yy in 0..h {
        let inset = if yy < cut {
            cut - yy
        } else if yy >= h - cut {
            yy - (h - 1 - cut)
        } else {
            0
        };
        for xx in inset..(w - inset) {
            blend_px(img, x + xx, y + yy, col, 1.0);
        }
    }
}

fn stroke_chamfer(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    cut: i32,
    col: Rgba<u8>,
    t: i32,
) {
    for yy in 0..h {
        let inset = if yy < cut {
            cut - yy
        } else if yy >= h - cut {
            yy - (h - 1 - cut)
        } else {
            0
        };
        for xx in inset..(w - inset) {
            let on_edge = yy < t
                || yy >= h - t
                || xx < inset + t
                || xx >= w - inset - t;
            if on_edge {
                blend_px(img, x + xx, y + yy, col, 1.0);
            }
        }
    }
}

fn fill_diamond(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, col: Rgba<u8>) {
    for dy in -r..=r {
        let span = r - dy.abs();
        for dx in -span..=span {
            blend_px(img, cx + dx, cy + dy, col, 1.0);
        }
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

fn draw_text(
    img: &mut RgbaImage,
    font: &FontArc,
    text: &str,
    size: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    align: Align,
    col: Rgba<u8>,
) {
    let scale = PxScale::from(size);
    let sf = font.as_scaled(scale);
    let mut glyphs = Vec::new();
    let mut pen_x = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            pen_x += sf.kern(p, gid);
        }
        glyphs.push((gid, pen_x));
        pen_x += sf.h_advance(gid);
        prev = Some(gid);
    }
    let text_w = pen_x;
    let start_x = match align {
        Align::Left => x as f32,
        Align::Center => x as f32 + ((w as f32 - text_w) * 0.5).max(0.0),
        Align::Right => x as f32 + (w as f32 - text_w).max(0.0),
    };
    let baseline = y as f32 + (h as f32 + sf.ascent() + sf.descent()) * 0.5;

    for (gid, gx) in glyphs {
        let g = gid.with_scale_and_position(scale, ab_glyph::point(start_x + gx, baseline));
        if let Some(outlined) = font.outline_glyph(g) {
            let bb = outlined.px_bounds();
            outlined.draw(|px, py, cov| {
                let dx = bb.min.x as i32 + px as i32;
                let dy = bb.min.y as i32 + py as i32;
                if dx >= x && dx < x + w && dy >= y && dy < y + h {
                    blend_px(img, dx, dy, col, cov);
                }
            });
        }
    }
}

fn draw_portrait(
    img: &mut RgbaImage,
    assets: &Assets,
    hero_id: u16,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    border: Rgba<u8>,
) {
    if let Some(src) = assets.portraits.get(&hero_id) {
        let resized = DynamicImage::ImageRgba8(src.clone())
            .resize_exact(w, h, FilterType::Lanczos3)
            .to_rgba8();
        image::imageops::overlay(img, &resized, x as i64, y as i64);
    } else {
        fill_rect(img, x, y, w as i32, h as i32, BG_SLATE_2);
    }
    stroke_rect(img, x, y, w as i32, h as i32, border, 1);
}

fn draw_icon_or_emblem(
    img: &mut RgbaImage,
    assets: &Assets,
    icon_id: Option<u16>,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    border: Rgba<u8>,
) {
    let wi = w as i32;
    let hi = h as i32;
    match icon_id {
        Some(ICON_ID_AUGMENT_BADGE) => {
            fill_chamfer(img, x, y, wi, hi, 3, BRONZE_WELL);
            fill_diamond(img, x + wi / 2, y + hi / 2, (hi / 3).max(4), BRONZE_GOLD);
            fill_diamond(img, x + wi / 2, y + hi / 2, (hi / 6).max(2), TEXT_IVORY);
            stroke_chamfer(img, x, y, wi, hi, 3, BRONZE_GOLD, 1);
            return;
        }
        Some(ICON_ID_REROLL_BADGE) => {
            fill_chamfer(img, x, y, wi, hi, 3, BG_SLATE_2);
            draw_text(
                img,
                &assets.font,
                "刷",
                (hi as f32 * 0.65).clamp(10.0, 15.0),
                x,
                y,
                wi,
                hi,
                Align::Center,
                BRONZE_GOLD,
            );
            stroke_chamfer(img, x, y, wi, hi, 3, BRONZE_DIM, 1);
            return;
        }
        Some(ICON_ID_LIFE_BADGE) => {
            fill_chamfer(img, x, y, wi, hi, 3, RADIANT_WELL);
            draw_text(
                img,
                &assets.font,
                "+1",
                (hi as f32 * 0.58).clamp(10.0, 14.0),
                x,
                y,
                wi,
                hi,
                Align::Center,
                WIN_POS,
            );
            stroke_chamfer(img, x, y, wi, hi, 3, RADIANT, 1);
            return;
        }
        _ => {}
    }

    if let Some(src) = icon_id.and_then(|id| assets.rpg_icons.get(&id)) {
        let resized = DynamicImage::ImageRgba8(src.clone())
            .resize_exact(w, h, FilterType::Lanczos3)
            .to_rgba8();
        image::imageops::overlay(img, &resized, x as i64, y as i64);
    } else {
        fill_rect(img, x, y, wi, hi, BG_EMPTY);
        fill_diamond(img, x + wi / 2, y + hi / 2, (hi / 4).max(3), BRONZE_DIM);
    }
    stroke_rect(img, x, y, wi, hi, border, 1);
}

fn format_commas(v: u32) -> String {
    let s = v.to_string();
    let b = s.as_bytes();
    let mut out = String::new();
    for (i, &c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c as char);
    }
    out
}

fn trunc(s: &str, max_c: usize) -> String {
    s.chars().take(max_c).collect()
}

fn draw_panel_shell_and_top(
    img: &mut RgbaImage,
    assets: &Assets,
    ox: i32,
    oy: i32,
    status_txt: &str,
    status_col: Rgba<u8>,
) {
    fill_chamfer(img, ox, oy, 360, 620, 8, BG_OBSIDIAN);
    fill_rect(img, ox + 1, oy + 1, 358, 33, BG_SLATE_1);
    fill_rect(img, ox + 1, oy + 34, 358, 1, BRONZE_DARK);
    stroke_chamfer(img, ox, oy, 360, 620, 8, BRONZE_DIM, 1);

    fill_diamond(img, ox + 14, oy + 17, 4, BRONZE_GOLD);
    draw_text(img, &assets.font, "FULCRUM", 12.0, ox + 22, oy, 62, 34, Align::Left, TEXT_IVORY);

    // [排位 BP | 迷乱奇境]
    fill_chamfer(img, ox + 68, oy + 7, 42, 20, 2, BG_SLATE_2);
    stroke_chamfer(img, ox + 68, oy + 7, 42, 20, 2, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "排位 BP", 8.5, ox + 68, oy + 7, 42, 20, Align::Center, TEXT_ASH);

    fill_chamfer(img, ox + 111, oy + 7, 46, 20, 2, BRONZE_WELL);
    stroke_chamfer(img, ox + 111, oy + 7, 46, 20, 2, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "迷乱奇境", 8.5, ox + 111, oy + 7, 46, 20, Align::Center, BRONZE_GOLD);

    fill_diamond(img, ox + 163, oy + 17, 3, status_col);
    draw_text(img, &assets.font, status_txt, 8.5, ox + 169, oy, 40, 34, Align::Left, TEXT_ASH);

    // Right controls: [⚙][穿透][置顶][重置][▴][×]
    let btns = [
        (210, 20, "", false),
        (232, 26, "穿透", false),
        (260, 26, "置顶", true),
        (288, 26, "重置", false),
        (316, 18, "▴", false),
        (336, 18, "×", false),
    ];
    for (bx, bw, lbl, act) in btns {
        fill_chamfer(img, ox + bx, oy + 7, bw, 20, 2, if act { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer(img, ox + bx, oy + 7, bw, 20, 2, if act { BRONZE_GOLD } else { BRONZE_DARK }, 1);
        if lbl.is_empty() {
            // Crisp 3-line drawer glyph (avoids missing U+2699 tofu in macOS Arial Unicode)
            for dy in [-4, 0, 4] {
                fill_rect(img, ox + bx + 6, oy + 17 + dy, 10, 1, TEXT_IVORY);
            }
        } else {
            draw_text(img, &assets.font, lbl, 10.0, ox + bx, oy + 7, bw, 20, Align::Center, if act { BRONZE_GOLD } else { TEXT_IVORY });
        }
    }

    // Footer
    fill_rect(img, ox + 1, oy + 592, 358, 27, BG_SLATE_1);
    fill_rect(img, ox + 1, oy + 592, 358, 1, BRONZE_DARK);
    fill_diamond(img, ox + 14, oy + 605, 3, WIN_POS);
    draw_text(img, &assets.font, "对局已连 · 识图就绪", 10.0, ox + 22, oy + 592, 200, 27, Align::Left, TEXT_ASH);
    fill_chamfer(img, ox + 270, oy + 596, 80, 19, 2, BG_SLATE_2);
    stroke_chamfer(img, ox + 270, oy + 596, 80, 19, 2, BRONZE_DIM, 1);
    draw_text(img, &assets.font, "Alt+R 重扫", 10.0, ox + 270, oy + 596, 80, 19, Align::Center, BRONZE_GOLD);
}

fn draw_hero_header_and_bottom_chassis(
    img: &mut RgbaImage,
    assets: &Assets,
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    ox: i32,
    oy: i32,
    gold: u32,
    selected_slot: Option<usize>,
) -> Vec<BuildSlotProgress> {
    let pad = 10;
    let cw = 340;
    fill_rect(img, ox + 1, oy + 34, 358, 54, BG_SLATE_1);
    fill_rect(img, ox + 1, oy + 88, 358, 1, BRONZE_DARK);

    if let Some(hid) = tracker.hero_id {
        draw_portrait(img, assets, hid, ox + pad, oy + 43, 64, 36, BRONZE_GOLD);
    }
    let hero_zh = tracker
        .hero_id
        .and_then(|id| db.hero(id))
        .map(|h| h.zh_name.as_str())
        .unwrap_or("森海飞霞");
    draw_text(
        img,
        &assets.font,
        &format!("{} · 第{}回合 木偶王", hero_zh, tracker.round.max(1)),
        13.0,
        ox + pad + 72,
        oy + 38,
        175,
        20,
        Align::Left,
        TEXT_IVORY,
    );
    draw_text(
        img,
        &assets.font,
        &format!("{} 金", format_commas(gold)),
        14.0,
        ox + pad + cw - 90,
        oy + 37,
        90,
        22,
        Align::Right,
        BRONZE_GOLD,
    );

    let arch = tracker
        .active_archetype_id()
        .and_then(|id| db.archetype(id));
    let arch_zh = arch.map(|a| a.zh_name.as_str()).unwrap_or("弹射暴击流");

    fill_chamfer(img, ox + pad + 72, oy + 61, 126, 21, 3, BG_SLATE_2);
    stroke_chamfer(img, ox + pad + 72, oy + 61, 126, 21, 3, BRONZE_DIM, 1);
    draw_text(
        img,
        &assets.font,
        &format!("{} ▾", trunc(arch_zh, 7)),
        11.0,
        ox + pad + 79,
        oy + 61,
        114,
        21,
        Align::Left,
        BRONZE_GOLD,
    );

    fill_chamfer(img, ox + pad + 204, oy + 61, 62, 21, 3, RADIANT_WELL);
    stroke_chamfer(img, ox + pad + 204, oy + 61, 62, 21, 3, RADIANT, 1);
    draw_text(img, &assets.font, "已锁死", 10.5, ox + pad + 204, oy + 61, 62, 21, Align::Center, WIN_POS);

    // 6-slot full build chassis (y = 402..516)
    fill_rect(img, ox + pad, oy + 399, cw, 1, BRONZE_DARK);
    draw_text(
        img,
        &assets.font,
        "六格出装方案 · 点击查看合成配方",
        10.5,
        ox + pad,
        oy + 402,
        cw,
        18,
        Align::Left,
        TEXT_ASH,
    );

    let slots = arch
        .map(|a| db.compute_build_slots_progress(a, tracker.round.max(1), &tracker.owned_items))
        .unwrap_or_default();
    let focus_idx = slots
        .iter()
        .enumerate()
        .filter(|(_, s)| !matches!(s.stage, SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady))
        .min_by_key(|(_, s)| s.buy_priority)
        .map(|(i, _)| i);

    for (i, sp) in slots.iter().take(6).enumerate() {
        let sx = ox + pad + (i as f32 * 57.6).round() as i32;
        let sy = oy + 422;
        let is_sel = selected_slot == Some(i);
        let (bg, border, role_col) = match sp.stage {
            SlotBuildStage::FinalOwned => (RADIANT_WELL, RADIANT, WIN_POS),
            SlotBuildStage::EarlyReady => (BG_SLATE_1, RADIANT_HALF, WIN_POS),
            _ if is_sel || focus_idx == Some(i) => (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD),
            _ => (BG_SLATE_1, BRONZE_DARK, TEXT_IRON),
        };
        fill_chamfer(img, sx, sy, 52, 66, 3, bg);
        stroke_chamfer(img, sx, sy, 52, 66, 3, border, if is_sel { 2 } else { 1 });

        let idef = db.item(&sp.active_target_item_id);
        draw_icon_or_emblem(img, assets, idef.map(|d| d.icon_id), sx + 3, sy + 3, 46, 34, border);
        let sname = idef.map(|d| trunc(&d.zh_name, 4)).unwrap_or_else(|| "装备".into());
        draw_text(img, &assets.font, &sname, 10.0, sx + 1, sy + 39, 50, 14, Align::Center, TEXT_IVORY);
        draw_text(img, &assets.font, sp.role.zh_label(), 9.5, sx + 1, sy + 52, 50, 12, Align::Center, role_col);
    }

    // Consumables strip (y = 493..516)
    draw_text(img, &assets.font, "消耗品托管", 10.0, ox + pad, oy + 493, 58, 20, Align::Left, TEXT_IRON);
    if let Some(a) = arch {
        let mut cx = ox + pad + 62;
        for cons in a.consumables.iter().take(2) {
            let idef = db.item(&cons.item_id);
            draw_icon_or_emblem(img, assets, idef.map(|d| d.icon_id), cx, oy + 495, 20, 15, BRONZE_DIM);
            let s = idef.map(|d| trunc(&d.zh_name, 4)).unwrap_or_else(|| "消耗品".into());
            draw_text(
                img,
                &assets.font,
                &format!("{}·{}", s, trunc(&cons.short_reason, 4)),
                10.0,
                cx + 24,
                oy + 493,
                110,
                20,
                Align::Left,
                TEXT_ASH,
            );
            cx += 138;
        }
    }

    // Skill strip (y = 518..588)
    fill_rect(img, ox + pad, oy + 518, cw, 1, BRONZE_DARK);
    draw_text(img, &assets.font, "下一级加点", 10.5, ox + pad, oy + 522, 72, 18, Align::Left, BRONZE_GOLD);
    let summary = arch.map(|a| a.skill_summary.as_str()).unwrap_or("主 1 副 2 有大点大");
    draw_text(img, &assets.font, summary, 10.5, ox + pad + 80, oy + 522, cw - 80, 18, Align::Right, TEXT_ASH);

    let next_slot = tracker.next_skill_slot(db);
    let keys = ["1 技能", "2 技能", "3 技能", "大招"];
    for i in 0..4usize {
        let bx = ox + pad + (i as i32) * 86;
        let is_next = next_slot == Some(i as u8);
        fill_chamfer(img, bx, oy + 544, 80, 38, 3, if is_next { BRONZE_WELL } else { BG_SLATE_1 });
        stroke_chamfer(img, bx, oy + 544, 80, 38, 3, if is_next { BRONZE_GOLD } else { BRONZE_DARK }, 1);
        let abil_icon = arch.map(|a| a.ability_icon_ids[i]).filter(|&id| id > 0);
        draw_icon_or_emblem(
            img,
            assets,
            abil_icon,
            bx + 4,
            oy + 551,
            24,
            24,
            if is_next { BRONZE_GOLD } else { BRONZE_DIM },
        );
        let abil = arch
            .and_then(|a| a.ability_zh_names.get(i))
            .filter(|s| !s.is_empty())
            .map(|s| trunc(s, 4))
            .unwrap_or_else(|| keys[i].to_string());
        draw_text(img, &assets.font, &abil, 10.0, bx + 31, oy + 546, 46, 17, Align::Left, if is_next { BRONZE_GOLD } else { TEXT_IVORY });
        draw_text(img, &assets.font, if is_next { "优先升级" } else { keys[i] }, 9.5, bx + 31, oy + 563, 46, 15, Align::Left, if is_next { WIN_POS } else { TEXT_IRON });
    }

    slots
}

fn render_panel_hero_pick(img: &mut RgbaImage, assets: &Assets, db: &RpgCatalogDb, ox: i32, oy: i32) {
    draw_panel_shell_and_top(img, assets, ox, oy, "等待选人", BRONZE_GOLD);
    let pad = 10;
    let cw = 340;

    // Filter pills
    for (rx, rw, lbl, act) in [
        (ox + pad, 96, "难度 · 木偶王", true),
        (ox + pad + 102, 92, "只看已解锁", true),
        (ox + pad + cw - 86, 86, "管理英雄池", false),
    ] {
        fill_chamfer(img, rx, oy + 40, rw, 22, 3, if act { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer(img, rx, oy + 40, rw, 22, 3, if act { BRONZE_GOLD } else { BRONZE_DARK }, 1);
        draw_text(img, &assets.font, lbl, 10.5, rx, oy + 40, rw, 22, Align::Center, if act { BRONZE_GOLD } else { TEXT_IVORY });
    }

    // Ally slots (CM chosen)
    draw_portrait(img, assets, 5, ox + pad, oy + 68, 46, 26, RADIANT);
    for i in 1..3 {
        let ax = ox + pad + i * 52;
        fill_chamfer(img, ax, oy + 68, 46, 26, 3, BG_EMPTY);
        stroke_chamfer(img, ax, oy + 68, 46, 26, 3, BRONZE_DARK, 1);
        draw_text(img, &assets.font, &format!("队友{}", i + 1), 10.0, ax, oy + 68, 46, 26, Align::Center, TEXT_IRON);
    }
    draw_text(img, &assets.font, "队伍缺前排抗伤", 10.5, ox + pad + 162, oy + 68, cw - 162, 26, Align::Left, TEXT_ASH);

    let unlocked: HashSet<u16> = db
        .catalog
        .heroes
        .iter()
        .filter(|h| h.default_unlocked)
        .map(|h| h.hero_id)
        .collect();
    let recs = recommend_rpg_heroes(db, &unlocked, &[5], 5, 5);
    for (idx, rec) in recs.iter().enumerate() {
        let cy = oy + 104 + (idx as i32) * 96;
        let is_top = idx == 0;
        fill_chamfer(img, ox + pad, cy, cw, 88, 5, if is_top { BRONZE_WELL } else { BG_SLATE_1 });
        stroke_chamfer(img, ox + pad, cy, cw, 88, 5, if is_top { BRONZE_GOLD } else { BRONZE_DARK }, 1);

        draw_portrait(img, assets, rec.hero_id, ox + pad + 8, cy + 8, 72, 40, if is_top { BRONZE_GOLD } else { BRONZE_DIM });

        fill_chamfer(img, ox + pad + 86, cy + 9, 34, 17, 2, if is_top { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer(img, ox + pad + 86, cy + 9, 34, 17, 2, if is_top { BRONZE_GOLD } else { BRONZE_DIM }, 1);
        draw_text(img, &assets.font, &rec.badge, 10.0, ox + pad + 86, cy + 9, 34, 17, Align::Center, if is_top { BRONZE_GOLD } else { TEXT_ASH });

        draw_text(img, &assets.font, &trunc(&rec.zh_name, 6), 13.0, ox + pad + 126, cy + 7, 130, 20, Align::Left, TEXT_IVORY);
        draw_text(img, &assets.font, &format!("{:.1}%", rec.d5_winrate * 100.0), 12.0, ox + pad + cw - 66, cy + 7, 58, 20, Align::Right, WIN_POS);

        let top_arch = db.archetypes_for_hero(rec.hero_id).into_iter().next();
        let sub = top_arch
            .map(|a| format!("{} · {}", rec.short_reason, trunc(&a.zh_name, 7)))
            .unwrap_or_else(|| rec.short_reason.clone());
        draw_text(img, &assets.font, &sub, 10.5, ox + pad + 86, cy + 30, cw - 94, 17, Align::Left, TEXT_ASH);

        draw_text(img, &assets.font, "六格出装", 9.5, ox + pad + 8, cy + 58, 44, 18, Align::Left, TEXT_IRON);
        if let Some(a) = top_arch {
            for (si, slot) in a.build_slots.iter().take(6).enumerate() {
                let iid = db.item(&slot.final_item).map(|d| d.icon_id);
                draw_icon_or_emblem(img, assets, iid, ox + pad + 52 + (si as i32) * 26, cy + 59, 20, 15, BRONZE_DARK);
            }
        }
    }
}

fn render_panel_trio(
    img: &mut RgbaImage,
    assets: &Assets,
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    trio_cards: &[TrioCardObservation],
    ox: i32,
    oy: i32,
) {
    draw_panel_shell_and_top(img, assets, ox, oy, "对局已连", WIN_POS);
    let _ = draw_hero_header_and_bottom_chassis(img, assets, db, tracker, ox, oy, tracker.gold, None);

    let pad = 10;
    let cw = 340;
    draw_text(img, &assets.font, "三选一实时建议 · 选主推", 11.0, ox + pad, oy + 92, cw, 20, Align::Left, BRONZE_GOLD);

    let decisions = solve_trio(db, tracker, trio_cards);
    let slot_names = ["左卡", "中卡", "右卡"];
    for (i, d) in decisions.iter().take(3).enumerate() {
        let cy = oy + 116 + (i as i32) * 94;
        let card = trio_cards.iter().find(|c| c.slot_idx == d.slot_idx);
        let (zh_name, icon_id) = card
            .and_then(|c| c.id.as_deref())
            .and_then(|id| {
                db.souvenir(id)
                    .map(|s| (s.zh_name.clone(), Some(s.icon_id)))
                    .or_else(|| db.affix(id).map(|a| (a.zh_name.clone(), Some(a.icon_id))))
            })
            .unwrap_or_else(|| ("未识清纪念品".into(), None));

        let (bg, border, badge_fg) = match d.rank {
            TrioRank::Primary => (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD),
            TrioRank::Secondary => (BG_SLATE_1, BRONZE_DIM, TEXT_IVORY),
            TrioRank::Avoid => (DIRE_WELL, DIRE, WIN_NEG),
            TrioRank::Uncertain => (BG_SLATE_1, TEXT_IRON, TEXT_ASH),
        };
        fill_chamfer(img, ox + pad, cy, cw, 86, 5, bg);
        stroke_chamfer(img, ox + pad, cy, cw, 86, 5, border, if d.rank == TrioRank::Primary { 2 } else { 1 });

        fill_chamfer(img, ox + pad + 8, cy + 8, 34, 16, 2, BG_SLATE_2);
        stroke_chamfer(img, ox + pad + 8, cy + 8, 34, 16, 2, BRONZE_DARK, 1);
        draw_text(img, &assets.font, slot_names[i], 9.5, ox + pad + 8, cy + 8, 34, 16, Align::Center, TEXT_ASH);

        draw_icon_or_emblem(img, assets, icon_id, ox + pad + 8, cy + 29, 40, 40, border);

        fill_chamfer(img, ox + pad + cw - 54, cy + 8, 46, 20, 3, BG_SLATE_2);
        stroke_chamfer(img, ox + pad + cw - 54, cy + 8, 46, 20, 3, border, 1);
        draw_text(img, &assets.font, &d.badge_text, 10.5, ox + pad + cw - 54, cy + 8, 46, 20, Align::Center, badge_fg);

        draw_text(img, &assets.font, &trunc(&zh_name, 10), 13.0, ox + pad + 58, cy + 8, 220, 22, Align::Left, TEXT_IVORY);
        draw_text(img, &assets.font, &d.reason, 11.0, ox + pad + 58, cy + 32, 220, 18, Align::Left, if d.rank == TrioRank::Primary { BRONZE_GOLD } else { TEXT_ASH });
        if let Some(ref cn) = d.curse_note {
            draw_text(img, &assets.font, cn, 10.5, ox + pad + 58, cy + 54, 210, 18, Align::Left, TEXT_IRON);
        }
        if d.rank == TrioRank::Uncertain {
            fill_chamfer(img, ox + pad + cw - 66, cy + 62, 58, 18, 2, BG_SLATE_2);
            stroke_chamfer(img, ox + pad + cw - 66, cy + 62, 58, 18, 2, BRONZE_DIM, 1);
            draw_text(img, &assets.font, "手动点选", 9.5, ox + pad + cw - 66, cy + 62, 58, 18, Align::Center, BRONZE_GOLD);
        }
    }
}

fn render_panel_shop(
    img: &mut RgbaImage,
    assets: &Assets,
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    res: &ShopSolveV2Result,
    ox: i32,
    oy: i32,
) {
    draw_panel_shell_and_top(img, assets, ox, oy, "对局已连", WIN_POS);
    let _ = draw_hero_header_and_bottom_chassis(img, assets, db, tracker, ox, oy, res.effective_gold, None);

    let pad = 10;
    let cw = 340;
    draw_text(img, &assets.font, "商店决策 · 推荐购买顺序", 11.0, ox + pad, oy + 92, 220, 20, Align::Left, BRONZE_GOLD);
    let rhint = if res.recommend_free_reroll && res.free_rerolls > 0 {
        format!("可免费刷 ({})", res.free_rerolls)
    } else if res.free_rerolls > 0 {
        format!("留{}次免费刷", res.free_rerolls)
    } else {
        format!("买后余 {} 金", format_commas(res.remaining_gold))
    };
    draw_text(
        img,
        &assets.font,
        &rhint,
        10.5,
        ox + pad + cw - 115,
        oy + 92,
        115,
        20,
        Align::Right,
        if res.recommend_free_reroll && res.free_rerolls > 0 {
            WIN_POS
        } else {
            TEXT_ASH
        },
    );

    let mut y = oy + 114;
    for act in res.actions.iter().take(6) {
        let is_trap = act.kind == LiveActionKind::AvoidTrap;
        let is_unc = act.kind == LiveActionKind::Uncertain;
        let row_h = if is_trap || is_unc { 38 } else { 49 };
        if y + row_h > oy + 398 {
            break;
        }
        let (card_bg, card_border, badge_fg) = match act.kind {
            LiveActionKind::FinishNow | LiveActionKind::FlashDealBuy => (RADIANT_WELL, RADIANT, WIN_POS),
            LiveActionKind::BuyAugment | LiveActionKind::BuyComponent(_) | LiveActionKind::BuyTempo | LiveActionKind::BuyExtraLife => (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD),
            LiveActionKind::PinColumn | LiveActionKind::FreeReroll => (BG_SLATE_1, BRONZE_DIM, TEXT_IVORY),
            LiveActionKind::AvoidTrap => (DIRE_WELL, DIRE, WIN_NEG),
            _ => (BG_SLATE_1, BRONZE_DARK, TEXT_ASH),
        };
        fill_chamfer(img, ox + pad, y, cw, row_h, 4, card_bg);
        stroke_chamfer(img, ox + pad, y, cw, row_h, 4, card_border, 1);

        let bh = if is_trap || is_unc { 20 } else { 22 };
        let by = y + (row_h - bh) / 2;
        fill_chamfer(img, ox + pad + 6, by, 58, bh, 3, card_bg);
        stroke_chamfer(img, ox + pad + 6, by, 58, bh, 3, card_border, 1);
        draw_text(img, &assets.font, &act.badge_text, 10.5, ox + pad + 6, by, 58, bh, Align::Center, badge_fg);

        let is_square_icon =
            act.kind == LiveActionKind::BuyAugment || act.location_hint == "右上强化";
        let (slot_w, iw, ih) = if is_trap || is_unc {
            if is_square_icon {
                (24i32, 20u32, 20u32)
            } else {
                (24i32, 24u32, 18u32)
            }
        } else if is_square_icon {
            (32i32, 26u32, 26u32)
        } else {
            (32i32, 32u32, 24u32)
        };
        let ix = ox + pad + 70 + (slot_w - iw as i32) / 2;
        let iy = y + (row_h - ih as i32) / 2;
        draw_icon_or_emblem(img, assets, act.icon_id, ix, iy, iw, ih, card_border);

        let tx = ox + pad + 70 + slot_w + 7;
        let tw = ox + pad + cw - 78 - tx;
        let sub = format!("{} · {}", act.location_hint, act.short_reason);
        if is_trap || is_unc {
            draw_text(img, &assets.font, &trunc(&act.title, 11), 11.5, tx, y + 3, tw, 17, Align::Left, TEXT_IVORY);
            draw_text(img, &assets.font, &sub, 10.0, tx, y + 19, tw, 15, Align::Left, WIN_NEG);
        } else {
            draw_text(img, &assets.font, &trunc(&act.title, 11), 12.0, tx, y + 6, tw, 19, Align::Left, TEXT_IVORY);
            draw_text(img, &assets.font, &sub, 10.0, tx, y + 26, tw, 16, Align::Left, TEXT_ASH);
        }

        let price_txt = if let Some(def) = act.deficit_gold {
            format!("差 {} 金", format_commas(def))
        } else if let Some(p) = act.price {
            format!("{} 金", format_commas(p))
        } else {
            String::new()
        };
        if !price_txt.is_empty() {
            let has_pill = !is_trap
                && !is_unc
                && (act.has_discount
                    || act.risk_note.is_some()
                    || matches!(act.affix_polarity, AffixPolarity::Positive(_)));
            let py = if has_pill { y + 6 } else { y + (row_h - 18) / 2 };
            draw_text(
                img,
                &assets.font,
                &price_txt,
                11.5,
                ox + pad + cw - 78,
                py,
                72,
                18,
                Align::Right,
                if act.deficit_gold.is_some() { TEXT_ASH } else if is_trap { WIN_NEG } else { BRONZE_GOLD },
            );
        }
        if act.has_discount && !is_trap {
            fill_chamfer(img, ox + pad + cw - 46, y + 26, 40, 15, 2, RADIANT_WELL);
            stroke_chamfer(img, ox + pad + cw - 46, y + 26, 40, 15, 2, RADIANT, 1);
            draw_text(img, &assets.font, "-20%", 9.5, ox + pad + cw - 46, y + 26, 40, 15, Align::Center, WIN_POS);
        } else if act.risk_note.is_some() && !is_trap && !is_unc {
            fill_chamfer(img, ox + pad + cw - 46, y + 26, 40, 15, 2, BG_SLATE_2);
            stroke_chamfer(img, ox + pad + cw - 46, y + 26, 40, 15, 2, BRONZE_DIM, 1);
            draw_text(img, &assets.font, "可净化", 9.0, ox + pad + cw - 46, y + 26, 40, 15, Align::Center, TEXT_ASH);
        } else if matches!(act.affix_polarity, AffixPolarity::Positive(_)) && !is_trap && !is_unc {
            fill_chamfer(img, ox + pad + cw - 46, y + 26, 40, 15, 2, BRONZE_WELL);
            stroke_chamfer(img, ox + pad + cw - 46, y + 26, 40, 15, 2, BRONZE_DIM, 1);
            draw_text(img, &assets.font, "带强化", 9.0, ox + pad + cw - 46, y + 26, 40, 15, Align::Center, BRONZE_GOLD);
        }

        y += row_h + 5;
    }
}

fn render_panel_combat_with_slot_recipe(
    img: &mut RgbaImage,
    assets: &Assets,
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    ox: i32,
    oy: i32,
) {
    draw_panel_shell_and_top(img, assets, ox, oy, "对局已连", WIN_POS);
    let slots = draw_hero_header_and_bottom_chassis(img, assets, db, tracker, ox, oy, tracker.gold, Some(1));

    let pad = 10;
    let cw = 340;
    draw_text(img, &assets.font, "当前优先合成目标 · 带图标小件配方", 11.0, ox + pad, oy + 92, cw, 20, Align::Left, BRONZE_GOLD);

    // Full underlying CombatCompact priority target card (Slot 0: Power Treads, Boots owned ✓)
    let card_y = oy + 114;
    let card_h = 132;
    fill_chamfer(img, ox + pad, card_y, cw, card_h, 5, BG_SLATE_1);
    stroke_chamfer(img, ox + pad, card_y, cw, card_h, 5, BRONZE_DIM, 1);
    if let Some(focus) = slots.first() {
        let idef = db.item(&focus.active_target_item_id);
        draw_icon_or_emblem(img, assets, idef.map(|d| d.icon_id), ox + pad + 10, card_y + 10, 44, 33, BRONZE_GOLD);
        let name = idef.map(|d| d.zh_name.as_str()).unwrap_or("动力鞋");
        draw_text(img, &assets.font, &format!("{} · {}", focus.role.zh_label(), name), 12.5, ox + pad + 62, card_y + 8, 170, 20, Align::Left, TEXT_IVORY);
        draw_text(img, &assets.font, &format!("差 {} 金", format_commas(focus.recipe.remaining_gold)), 11.5, ox + pad + cw - 92, card_y + 8, 82, 20, Align::Right, BRONZE_GOLD);
        draw_text(img, &assets.font, &format!("总价 {} 金 · 已齐速度之靴", format_commas(focus.recipe.total_cost)), 10.0, ox + pad + 62, card_y + 28, 220, 16, Align::Left, TEXT_ASH);

        let mut comps: Vec<(&str, bool)> = Vec::new();
        for c in &focus.recipe.owned_components {
            comps.push((c.as_str(), true));
        }
        for c in &focus.recipe.missing_components {
            comps.push((c.as_str(), false));
        }
        let pill_w = (cw - 26) / 2;
        for (idx, (cid, owned)) in comps.iter().take(4).enumerate() {
            let col = (idx % 2) as i32;
            let row = (idx / 2) as i32;
            let cx = ox + pad + 10 + col * (pill_w + 6);
            let cy = card_y + 50 + row * 30;
            fill_chamfer(img, cx, cy, pill_w, 25, 3, if *owned { RADIANT_WELL } else { BG_SLATE_2 });
            stroke_chamfer(img, cx, cy, pill_w, 25, 3, if *owned { RADIANT } else { BRONZE_DARK }, 1);
            let cdef = db.item(cid);
            draw_icon_or_emblem(img, assets, cdef.map(|d| d.icon_id), cx + 4, cy + 3, 24, 18, if *owned { RADIANT } else { BRONZE_DIM });
            let cname = cdef.map(|d| trunc(&d.zh_name, 5)).unwrap_or_else(|| "散件".into());
            draw_text(img, &assets.font, &cname, 10.5, cx + 32, cy, pill_w - 74, 25, Align::Left, if *owned { WIN_POS } else { TEXT_IVORY });
            let rtxt = if *owned { "✓".to_string() } else { format!("{}金", cdef.map(|d| d.cost).unwrap_or(0)) };
            draw_text(img, &assets.font, &rtxt, 10.5, cx + pill_w - 44, cy, 39, 25, Align::Right, if *owned { WIN_POS } else { BRONZE_GOLD });
        }
    }

    // Owned Souvenirs & Affixes summary strip below card (matches ui_rpg.rs CombatCompact)
    let sy = card_y + card_h + 10;
    draw_text(img, &assets.font, "已持有纪念品与强化", 10.5, ox + pad, sy, 180, 18, Align::Left, TEXT_ASH);
    fill_chamfer(img, ox + pad + cw - 72, sy, 72, 18, 2, BG_SLATE_2);
    stroke_chamfer(img, ox + pad + cw - 72, sy, 72, 18, 2, BRONZE_DIM, 1);
    draw_text(img, &assets.font, "+ 手动补录", 9.5, ox + pad + cw - 72, sy, 72, 18, Align::Center, BRONZE_GOLD);

    // Floating SlotRecipe(1) popover directly above the 6-slot chassis (Dragon Lance -> Hurricane Pike)
    let px = ox + pad + 4;
    let py = oy + 266;
    let pw = cw - 8;
    let ph = 128;
    fill_chamfer(img, px, py, pw, ph, 6, BG_OBSIDIAN);
    stroke_chamfer(img, px, py, pw, ph, 6, BRONZE_GOLD, 2);

    if let Some(sp) = slots.get(1) {
        let idef = db.item(&sp.active_target_item_id);
        draw_icon_or_emblem(img, assets, idef.map(|d| d.icon_id), px + 10, py + 9, 44, 33, BRONZE_GOLD);
        let name = idef.map(|d| d.zh_name.as_str()).unwrap_or("魔龙枪");
        draw_text(img, &assets.font, &format!("槽位弹层 · {}", name), 12.0, px + 62, py + 8, 165, 18, Align::Left, TEXT_IVORY);
        draw_text(img, &assets.font, &format!("差 {} 金", format_commas(sp.recipe.remaining_gold)), 11.5, px + pw - 92, py + 8, 82, 18, Align::Right, BRONZE_GOLD);
        draw_text(img, &assets.font, "过渡路径 · 魔龙枪 → 飓风长戟", 10.0, px + 62, py + 27, 240, 16, Align::Left, TEXT_ASH);
        fill_rect(img, px + 10, py + 47, pw - 20, 1, BRONZE_DARK);

        let mut comps: Vec<(&str, bool)> = Vec::new();
        for c in &sp.recipe.owned_components {
            comps.push((c.as_str(), true));
        }
        for c in &sp.recipe.missing_components {
            comps.push((c.as_str(), false));
        }
        let pill_w = (pw - 26) / 2;
        for (idx, (cid, owned)) in comps.iter().take(4).enumerate() {
            let col = (idx % 2) as i32;
            let row = (idx / 2) as i32;
            let cx = px + 10 + col * (pill_w + 6);
            let cy = py + 54 + row * 31;
            fill_chamfer(img, cx, cy, pill_w, 26, 3, if *owned { RADIANT_WELL } else { BG_SLATE_2 });
            stroke_chamfer(img, cx, cy, pill_w, 26, 3, if *owned { RADIANT } else { BRONZE_DARK }, 1);
            let cdef = db.item(cid);
            draw_icon_or_emblem(img, assets, cdef.map(|d| d.icon_id), cx + 4, cy + 4, 24, 18, if *owned { RADIANT } else { BRONZE_DIM });
            let cname = cdef.map(|d| trunc(&d.zh_name, 5)).unwrap_or_else(|| "散件".into());
            draw_text(img, &assets.font, &cname, 10.5, cx + 32, cy, pill_w - 74, 26, Align::Left, if *owned { WIN_POS } else { TEXT_IVORY });
            let rtxt = if *owned { "✓".to_string() } else { format!("{}金", cdef.map(|d| d.cost).unwrap_or(0)) };
            draw_text(img, &assets.font, &rtxt, 10.5, cx + pill_w - 44, cy, 39, 26, Align::Right, if *owned { WIN_POS } else { BRONZE_GOLD });
        }
    }
}

fn render_collapsed_capsule(img: &mut RgbaImage, assets: &Assets, ox: i32, oy: i32, gold: u32) {
    fill_chamfer(img, ox, oy, 324, 40, 5, BG_OBSIDIAN);
    stroke_chamfer(img, ox, oy, 324, 40, 5, BRONZE_GOLD, 1);
    fill_rect(img, ox + 2, oy + 6, 3, 28, BRONZE_GOLD);

    fill_chamfer(img, ox + 8, oy + 10, 34, 20, 2, BRONZE_WELL);
    stroke_chamfer(img, ox + 8, oy + 10, 34, 20, 2, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "迷乱奇境", 8.5, ox + 8, oy + 10, 44, 20, Align::Center, BRONZE_GOLD);
    draw_text(img, &assets.font, "弹射暴击流", 11.0, ox + 46, oy, 60, 40, Align::Left, TEXT_IVORY);

    fill_chamfer(img, ox + 108, oy + 10, 110, 20, 2, BG_SLATE_2);
    stroke_chamfer(img, ox + 108, oy + 10, 110, 20, 2, BRONZE_DIM, 1);
    draw_text(img, &assets.font, "动力鞋 差900", 10.0, ox + 108, oy + 10, 110, 20, Align::Center, TEXT_IVORY);

    draw_text(img, &assets.font, &format!("{} 金", format_commas(gold)), 11.5, ox + 220, oy, 74, 40, Align::Right, BRONZE_GOLD);
    draw_text(img, &assets.font, "▼", 11.0, ox + 296, oy + 7, 22, 26, Align::Center, BRONZE_GOLD);
}

fn draw_overlay_badges_on_image(
    img: &mut RgbaImage,
    assets: &Assets,
    badges: &[OverlayBadge],
    coord_scale: f32,
    ui_scale: f32,
) {
    for b in badges {
        let rx = (b.rect.x as f32 * coord_scale).round() as i32;
        let ry = (b.rect.y as f32 * coord_scale).round() as i32;
        let rw = (b.rect.w as f32 * coord_scale).round().max(8.0) as i32;
        let rh = (b.rect.h as f32 * coord_scale).round().max(8.0) as i32;

        let (pill_bg, pill_border, action_fg, reason_fg) = match b.style {
            OverlayBadgeStyle::EmeraldFinish => (RADIANT_WELL, RADIANT, WIN_POS, WIN_POS),
            OverlayBadgeStyle::BronzePrimary => (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD, TEXT_IVORY),
            OverlayBadgeStyle::BronzeLock => (BG_SLATE_1, BRONZE_DIM, TEXT_IVORY, TEXT_ASH),
            OverlayBadgeStyle::CrimsonAvoid => (DIRE_WELL, DIRE, WIN_NEG, WIN_NEG),
            OverlayBadgeStyle::IronUncertain => (BG_SLATE_1, TEXT_IRON, TEXT_ASH, TEXT_IRON),
        };

        let is_compact = (rw as f32) < 96.0 * ui_scale || (rh as f32) < 48.0 * ui_scale;
        let cut = (5.0 * ui_scale).round() as i32;
        let stroke_t = if b.highlight_card {
            (2.5 * ui_scale).round().max(2.0) as i32
        } else {
            (1.6 * ui_scale).round().max(1.0) as i32
        };
        stroke_chamfer(img, rx, ry, rw, rh, cut, pill_border, stroke_t);

        let pill_w = ((b.action_label.chars().count() as f32 * 11.5 + 18.0).clamp(44.0, 120.0) * ui_scale).round() as i32;
        let pill_h = (22.0 * ui_scale).round() as i32;
        let (px, py) = if is_compact {
            ((rx + (rw - pill_w) / 2).max(2), (ry - pill_h - (4.0 * ui_scale) as i32).max(2))
        } else {
            (rx + (6.0 * ui_scale) as i32, (ry - (8.0 * ui_scale) as i32).max(2))
        };
        fill_chamfer(img, px, py, pill_w, pill_h, (4.0 * ui_scale) as i32, pill_bg);
        stroke_chamfer(img, px, py, pill_w, pill_h, (4.0 * ui_scale) as i32, pill_border, (1.4 * ui_scale).max(1.0) as i32);
        draw_text(img, &assets.font, &b.action_label, 12.0 * ui_scale, px, py, pill_w, pill_h, Align::Center, action_fg);

        if !b.short_reason.is_empty() {
            let tag_w = ((b.short_reason.chars().count() as f32 * 10.5 + 16.0).clamp(56.0, 144.0) * ui_scale).round() as i32;
            let tag_h = (20.0 * ui_scale).round() as i32;
            let (tx, ty) = if is_compact {
                ((rx + (rw - tag_w) / 2).max(2), ry + rh + (4.0 * ui_scale) as i32)
            } else {
                (rx + (8.0 * ui_scale) as i32, ry + rh - tag_h - (8.0 * ui_scale) as i32)
            };
            fill_chamfer(img, tx, ty, tag_w, tag_h, (3.0 * ui_scale) as i32, BG_OBSIDIAN);
            stroke_chamfer(img, tx, ty, tag_w, tag_h, (3.0 * ui_scale) as i32, pill_border, (1.1 * ui_scale).max(1.0) as i32);
            draw_text(img, &assets.font, &b.short_reason, 10.5 * ui_scale, tx, ty, tag_w, tag_h, Align::Center, reason_fg);
        }
    }
}

pub fn cmd_verify_rpg_v2(root: &Path, args: &[String]) -> Result<(), String> {
    let mut out_dir = PathBuf::from("/Users/rin/.rin/work/fulcrum");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out-dir" {
            if let Some(p) = args.get(i + 1) {
                out_dir = PathBuf::from(p);
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    let assets = Assets::load(root)?;
    let cat_bytes = fs::read(root.join("assets").join("rpg_catalog.json"))
        .map_err(|e| format!("read rpg_catalog.json: {e}"))?;
    let db = RpgCatalogDb::from_json(&cat_bytes)?;

    // Build Hoodwink (123) Round 2, 1,206 gold, Boots of Speed owned
    let mut tracker = BuildTracker::new();
    tracker.set_hero(123, &db);
    tracker.manual_select_archetype("hoodwink_acorn", &db);
    tracker.set_round(2);
    tracker.gold = 1206;
    tracker.owned_items.push("item_boots".into());

    // Load real 4K screenshot `20261226-screen2.png` and run REAL segmenter + pixel-band detectors
    let screen2_path = PathBuf::from("/Users/rin/.rin/work/fulcrum/live-captures/20261226-screen2.png");
    let screen2_img = image::open(&screen2_path)
        .map_err(|e| format!("open {}: {e}", screen2_path.display()))?;
    let screen2_rgb = screen2_img.to_rgb8();
    let (sw, sh) = screen2_rgb.dimensions();
    let layout = shop_board_layout(sw, sh);

    let col1_segs = segment_column_components(screen2_rgb.as_raw(), sw, sh, &layout.columns[0]);
    let col2_segs = segment_column_components(screen2_rgb.as_raw(), sw, sh, &layout.columns[1]);
    let col3_segs = segment_column_components(screen2_rgb.as_raw(), sw, sh, &layout.columns[2]);

    let aug_pol = detect_polarity_band(
        screen2_rgb.as_raw(),
        sw as usize,
        sh as usize,
        layout.augment.polarity_band_rect,
    );
    let aug_rarity = match aug_pol {
        AffixPolarity::Positive(r) => Some(r),
        _ => Some(AffixRarity::Common),
    };
    let deal0_disc = detect_discount_badge(
        screen2_rgb.as_raw(),
        sw as usize,
        sh as usize,
        layout.flash_deals[0].discount_badge_rect,
    );
    let deal1_disc = detect_discount_badge(
        screen2_rgb.as_raw(),
        sw as usize,
        sh as usize,
        layout.flash_deals[1].discount_badge_rect,
    );

    // Populate ShopBoardObservation with real segmented rects + real screen2 OCR ground truth
    let col1_comps = col1_segs
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let (item_id, price, base_price, affix_text) = match idx {
                0 => (Some("item_blade_of_alacrity".into()), Some(1000), Some(1000), Some("力量: -3".into())),
                1 => (Some("item_belt_of_strength".into()), Some(560), Some(450), Some("密林奔走 加成持续时间: +1.5".into())),
                _ => (None, Some(550), Some(550), None),
            };
            ShopComponentObs {
                col_idx: 0,
                row_idx: idx as u8,
                kind: s.kind,
                card_rect: s.card_rect,
                item_id,
                icon_confidence: 0.96,
                price,
                base_price,
                price_confidence: 0.96,
                is_owned: s.is_owned,
                has_discount: s.has_discount,
                affix_polarity: s.affix_polarity,
                affix_text,
            }
        })
        .collect();
    let col2_comps = col2_segs
        .iter()
        .enumerate()
        .map(|(idx, s)| ShopComponentObs {
            col_idx: 1,
            row_idx: idx as u8,
            kind: s.kind,
            card_rect: s.card_rect,
            item_id: match idx {
                0 => Some("item_staff_of_wizardry".into()),
                1 => Some("item_void_stone".into()),
                2 => Some("item_wind_lace".into()),
                _ => None,
            },
            icon_confidence: 0.95,
            price: Some(800),
            base_price: Some(800),
            price_confidence: 0.95,
            is_owned: s.is_owned,
            has_discount: s.has_discount,
            affix_polarity: s.affix_polarity,
            affix_text: None,
        })
        .collect();
    let col3_comps = col3_segs
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let (item_id, price, base_price, affix_text) = match idx {
                0 => (Some("item_boots".into()), None, Some(500), None),
                1 => (Some("item_ring_of_basilius".into()), Some(425), Some(425), None),
                2 => (
                    Some("item_wizard_hat".into()),
                    Some(250),
                    Some(250),
                    Some("野地奇袭 作用范围: +65".into()),
                ),
                _ => (None, Some(550), Some(550), None),
            };
            ShopComponentObs {
                col_idx: 2,
                row_idx: idx as u8,
                kind: s.kind,
                card_rect: s.card_rect,
                item_id,
                icon_confidence: 0.95,
                price: if s.is_owned { None } else { price },
                base_price,
                price_confidence: if s.is_owned { 0.0 } else { 0.95 },
                is_owned: s.is_owned,
                has_discount: s.has_discount,
                affix_polarity: s.affix_polarity,
                affix_text,
            }
        })
        .collect();

    let obs = ShopBoardObservation {
        columns: vec![
            ShopColumnObs {
                col_idx: 0,
                header_rect: layout.columns[0].header_rect,
                pin_rect: layout.columns[0].pin_rect,
                is_pinned: false,
                item_id: Some("item_dragon_lance".into()),
                icon_confidence: 0.97,
                total_price: Some(2110),
                price_confidence: 0.97,
                components: col1_comps,
            },
            ShopColumnObs {
                col_idx: 1,
                header_rect: layout.columns[1].header_rect,
                pin_rect: layout.columns[1].pin_rect,
                is_pinned: false,
                item_id: Some("item_cyclone".into()),
                icon_confidence: 0.95,
                total_price: Some(2600),
                price_confidence: 0.95,
                components: col2_comps,
            },
            ShopColumnObs {
                col_idx: 2,
                header_rect: layout.columns[2].header_rect,
                pin_rect: layout.columns[2].pin_rect,
                is_pinned: false,
                item_id: Some("item_arcane_boots".into()),
                icon_confidence: 0.95,
                total_price: Some(1300),
                price_confidence: 0.95,
                components: col3_comps,
            },
        ],
        augment: Some(ShopAugmentObs {
            card_rect: layout.augment.card_rect,
            pin_rect: layout.augment.pin_rect,
            is_pinned: false,
            positive_text: Some("野地奇袭 作用范围: +65".into()),
            rarity: aug_rarity,
            curse_text: Some("攻击速度: -5".into()),
            price: Some(500),
            price_confidence: 0.97,
        }),
        flash_deals: vec![
            ShopFlashDealObs {
                deal_idx: 0,
                card_rect: layout.flash_deals[0].card_rect,
                item_id: Some("item_blink".into()),
                icon_confidence: 0.96,
                price: Some(1800),
                original_price: Some(2250),
                price_confidence: 0.96,
                has_discount: deal0_disc,
            },
            ShopFlashDealObs {
                deal_idx: 1,
                card_rect: layout.flash_deals[1].card_rect,
                item_id: Some("item_aghanims_shard".into()),
                icon_confidence: 0.97,
                price: Some(1120),
                original_price: Some(1400),
                price_confidence: 0.97,
                has_discount: deal1_disc,
            },
        ],
        extra_life: Some(ShopExtraLifeObs {
            card_rect: layout.extra_life.card_rect,
            price: Some(800),
            price_confidence: 0.96,
            current_lives: Some(2),
            max_lives: Some(3),
        }),
        reroll: Some(ShopRerollObs {
            button_rect: layout.reroll_rect,
            free_rerolls: 1,
            paid_cost: None,
        }),
        visual_gold: Some(1206),
    };
    let shop_res = solve_shop_v2(&db, &tracker, &obs, 1206, 150);

    // Real 3-pick-1 souvenir observation calibrated to `20261226-souvenir-3choice.png`
    let trio_layout = trio_popup_layout(sw, sh);
    let hw_souvs: Vec<String> = db
        .catalog
        .souvenirs
        .iter()
        .filter(|s| {
            (s.hero_id == Some(123) || s.hero_id.is_none())
                && s.souvenir_id != "item_dark_carnival_relic_monkeys_paw"
                && s.souvenir_id != "item_dark_carnival_relic_riftshadow_crystal"
        })
        .take(3)
        .map(|s| s.souvenir_id.clone())
        .collect();
    let trio_cards = vec![
        TrioCardObservation {
            slot_idx: 0,
            screen_rect: trio_layout.cards[0].card_rect,
            kind: TrioCardKind::Souvenir,
            id: hw_souvs.first().cloned(),
            confidence: 0.94,
            curse_text: Some("失去3点全属性".into()),
        },
        TrioCardObservation {
            slot_idx: 1,
            screen_rect: trio_layout.cards[1].card_rect,
            kind: TrioCardKind::Souvenir,
            id: hw_souvs.get(1).cloned(),
            confidence: 0.91,
            curse_text: Some("失去7%最大生命值".into()),
        },
        TrioCardObservation {
            slot_idx: 2,
            screen_rect: trio_layout.cards[2].card_rect,
            kind: TrioCardKind::Souvenir,
            id: hw_souvs.get(2).cloned(),
            confidence: 0.89,
            curse_text: Some("失去5%攻击速度".into()),
        },
    ];

    // 1. Compose 4-state verification grid (1576 x 760 <= 1800px wide)
    let pad = 32i32;
    let gap = 24i32;
    let header_h = 34i32;
    let canvas_w = (pad * 2 + 360 * 4 + gap * 3) as u32; // 1576px
    let canvas_h = (pad + header_h + 620 + 18 + 40 + pad) as u32; // 760px
    let mut grid = RgbaImage::from_pixel(canvas_w, canvas_h, BG_BACKDROP);

    let labels = [
        "阶段 1 · 开局选人 (HeroPick · 含六格出装微缩预览)",
        "阶段 2 · 三选一决策 (TrioDecision · 含红条诅咒附注)",
        "阶段 3 · 商店实时决策 (ShopDecision · 森海飞霞 1,206 金)",
        "阶段 4 · 战斗备战 + SlotRecipe 配方弹层",
    ];
    for (idx, lbl) in labels.iter().enumerate() {
        let ox = pad + (idx as i32) * (360 + gap);
        draw_text(&mut grid, &assets.font, lbl, 13.0, ox, pad, 360, 24, Align::Left, BRONZE_GOLD);
    }

    let py = pad + header_h;
    render_panel_hero_pick(&mut grid, &assets, &db, pad, py);
    render_panel_trio(&mut grid, &assets, &db, &tracker, &trio_cards, pad + 360 + gap, py);
    render_panel_shop(&mut grid, &assets, &db, &tracker, &shop_res, pad + (360 + gap) * 2, py);
    render_panel_combat_with_slot_recipe(&mut grid, &assets, &db, &tracker, pad + (360 + gap) * 3, py);

    // Bottom bar: Collapsed 324x40 capsule showcase
    let cap_y = py + 620 + 16;
    draw_text(
        &mut grid,
        &assets.font,
        "战斗默认折叠胶囊 (324×40 DIP) →",
        13.0,
        pad + (360 + gap) * 2 + 120,
        cap_y,
        240,
        40,
        Align::Right,
        TEXT_ASH,
    );
    render_collapsed_capsule(&mut grid, &assets, pad + (360 + gap) * 3 + 18, cap_y, 1206);

    fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let grid_path = out_dir.join("rpg_v2_ui_verify_grid.png");
    DynamicImage::ImageRgba8(grid)
        .save_with_format(&grid_path, ImageFormat::Png)
        .map_err(|e| format!("save {}: {e}", grid_path.display()))?;
    println!(
        "Wrote 4-state verification grid -> {} ({}x{})",
        grid_path.display(),
        canvas_w,
        canvas_h
    );

    // 2. Render 4K Overlay Verification Preview on real `20261226-screen2.png` (width = 1800px)
    let target_w = 1800u32;
    let coord_scale = target_w as f32 / sw as f32;
    let target_h = (sh as f32 * coord_scale).round() as u32;
    let mut ov_canvas = screen2_img
        .resize_exact(target_w, target_h, FilterType::Lanczos3)
        .to_rgba8();
    let ui_scale = (target_h as f32 / 1080.0).clamp(0.85, 2.0);
    draw_overlay_badges_on_image(&mut ov_canvas, &assets, &shop_res.badges, coord_scale, ui_scale);

    let ov_path = out_dir.join("rpg_v2_overlay_verify.png");
    DynamicImage::ImageRgba8(ov_canvas)
        .save_with_format(&ov_path, ImageFormat::Png)
        .map_err(|e| format!("save {}: {e}", ov_path.display()))?;
    println!(
        "Wrote 4K overlay verification preview -> {} ({}x{}, {} badges)",
        ov_path.display(),
        target_w,
        target_h,
        shop_res.badges.len()
    );

    Ok(())
}

/// Pure-Rust offscreen verification collage (`<= 1800px`) showcasing:
/// 1. Mode 1 (`460×600`) top bar with bronze update micro-badge (`↑ v0.2.1`) lit up
/// 2. Mode 2 (`360×620`) top bar with bronze update micro-badge (`↑ v0.2.1`) lit up
/// 3. Mode 2 (`360×620`) `ToolDrawer` open with version & `立即更新` / `检查更新` bar
pub fn cmd_verify_updater(root: &Path, args: &[String]) -> Result<(), String> {
    let mut out_path = PathBuf::from("/Users/rin/.rin/work/fulcrum/updater_ui_verify.png");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" {
            if let Some(p) = args.get(i + 1) {
                out_path = PathBuf::from(p);
                i += 2;
                continue;
            }
        }
        i += 1;
    }

    let assets = Assets::load(root)?;
    let cat_bytes = fs::read(root.join("assets").join("rpg_catalog.json"))
        .map_err(|e| format!("read rpg_catalog.json: {e}"))?;
    let db = RpgCatalogDb::from_json(&cat_bytes)?;

    let mut tracker = BuildTracker::new();
    tracker.set_hero(123, &db);
    tracker.manual_select_archetype("hoodwink_acorn", &db);
    tracker.set_round(2);
    tracker.gold = 1206;
    tracker.owned_items.push("item_boots".into());

    let layout = shop_board_layout(1280, 720);
    let obs = ShopBoardObservation {
        columns: vec![ShopColumnObs {
            col_idx: 0,
            header_rect: layout.columns[0].header_rect,
            pin_rect: layout.columns[0].pin_rect,
            is_pinned: false,
            item_id: Some("item_dragon_lance".into()),
            icon_confidence: 0.96,
            total_price: Some(2110),
            price_confidence: 0.96,
            components: vec![
                ShopComponentObs {
                    col_idx: 0,
                    row_idx: 0,
                    kind: fulcrum::core::rpg::shop_solver::ComponentCardKind::Affixed,
                    card_rect: layout.columns[0].stack_rect,
                    item_id: Some("item_blade_of_alacrity".into()),
                    icon_confidence: 0.96,
                    price: Some(1000),
                    base_price: Some(1000),
                    price_confidence: 0.96,
                    is_owned: false,
                    has_discount: false,
                    affix_polarity: AffixPolarity::NegativeCurse,
                    affix_text: Some("力量: -3".into()),
                },
                ShopComponentObs {
                    col_idx: 0,
                    row_idx: 1,
                    kind: fulcrum::core::rpg::shop_solver::ComponentCardKind::Affixed,
                    card_rect: layout.columns[0].stack_rect,
                    item_id: Some("item_belt_of_strength".into()),
                    icon_confidence: 0.96,
                    price: Some(560),
                    base_price: Some(450),
                    price_confidence: 0.96,
                    is_owned: false,
                    has_discount: true,
                    affix_polarity: AffixPolarity::Positive(AffixRarity::Common),
                    affix_text: Some("密林奔走 持续: +1.5".into()),
                },
            ],
        }],
        augment: Some(ShopAugmentObs {
            card_rect: layout.augment.card_rect,
            pin_rect: layout.augment.pin_rect,
            is_pinned: false,
            positive_text: Some("野地奇袭 范围: +65".into()),
            rarity: Some(AffixRarity::Common),
            curse_text: Some("攻击速度: -5".into()),
            price: Some(500),
            price_confidence: 0.96,
        }),
        flash_deals: vec![ShopFlashDealObs {
            deal_idx: 1,
            card_rect: layout.flash_deals[1].card_rect,
            item_id: Some("item_aghanims_shard".into()),
            icon_confidence: 0.97,
            price: Some(1120),
            original_price: Some(1400),
            price_confidence: 0.97,
            has_discount: true,
        }],
        extra_life: Some(ShopExtraLifeObs {
            card_rect: layout.extra_life.card_rect,
            price: Some(800),
            price_confidence: 0.96,
            current_lives: Some(2),
            max_lives: Some(3),
        }),
        reroll: Some(ShopRerollObs {
            button_rect: layout.reroll_rect,
            free_rerolls: 1,
            paid_cost: None,
        }),
        visual_gold: Some(1206),
    };
    let shop_res = solve_shop_v2(&db, &tracker, &obs, 1206, 150);

    let pad = 28i32;
    let gap = 24i32;
    let header_h = 34i32;
    let canvas_w = (pad * 2 + 460 + gap + 360 + gap + 360) as u32; // 1284px <= 1800px
    let canvas_h = (pad + header_h + 620 + pad) as u32; // 710px
    let mut img = RgbaImage::from_pixel(canvas_w, canvas_h, BG_BACKDROP);

    let x1 = pad;
    let x2 = x1 + 460 + gap;
    let x3 = x2 + 360 + gap;
    let py = pad + header_h;

    draw_text(
        &mut img,
        &assets.font,
        "Mode 1 (排位 BP) · 顶栏发现新版微标亮起",
        13.0,
        x1,
        pad,
        460,
        24,
        Align::Left,
        BRONZE_GOLD,
    );
    draw_text(
        &mut img,
        &assets.font,
        "Mode 2 (迷乱奇境) · 顶栏微标亮起",
        13.0,
        x2,
        pad,
        360,
        24,
        Align::Left,
        BRONZE_GOLD,
    );
    draw_text(
        &mut img,
        &assets.font,
        "Mode 2 ToolDrawer · 版本号与检查更新入口",
        13.0,
        x3,
        pad,
        360,
        24,
        Align::Left,
        BRONZE_GOLD,
    );

    // Panel 1: Mode 1 (460x600) with bronze update micro-badge
    render_mode1_with_update_badge(&mut img, &assets, x1, py + 10, "↑ v0.2.1");

    // Panel 2: Mode 2 ShopDecision (360x620) with bronze update micro-badge in top bar
    render_panel_shop(&mut img, &assets, &db, &tracker, &shop_res, x2, py);
    // Overlay Mode 2 top bar update badge over status area (matches ui_rpg.rs)
    fill_rect(&mut img, x2 + 150, py + 4, 82, 26, BG_SLATE_1);
    fill_diamond(&mut img, x2 + 155, py + 17, 3, WIN_POS);
    fill_chamfer(&mut img, x2 + 162, py + 7, 66, 20, 2, BRONZE_WELL);
    stroke_chamfer(&mut img, x2 + 162, py + 7, 66, 20, 2, BRONZE_GOLD, 1);
    draw_text(
        &mut img,
        &assets.font,
        "↑ v0.2.1",
        10.0,
        x2 + 162,
        py + 7,
        66,
        20,
        Align::Center,
        BRONZE_GOLD,
    );

    // Panel 3: Mode 2 ToolDrawer open showing version & update bar
    render_panel_shop(&mut img, &assets, &db, &tracker, &shop_res, x3, py);
    render_tool_drawer_with_update_bar(&mut img, &assets, &db, &tracker, x3, py);

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    DynamicImage::ImageRgba8(img)
        .save_with_format(&out_path, ImageFormat::Png)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Wrote updater verification collage -> {} ({}x{})",
        out_path.display(),
        canvas_w,
        canvas_h
    );
    Ok(())
}

fn render_mode1_with_update_badge(
    img: &mut RgbaImage,
    assets: &Assets,
    ox: i32,
    oy: i32,
    badge_label: &str,
) {
    let w = 460;
    let h = 600;
    fill_chamfer(img, ox, oy, w, h, 8, BG_OBSIDIAN);
    fill_rect(img, ox + 1, oy + 1, w - 2, 33, BG_SLATE_1);
    fill_rect(img, ox + 9, oy + 1, (w - 18) / 2, 2, RADIANT);
    fill_rect(img, ox + 9 + (w - 18) / 2, oy + 1, (w - 18) / 2, 2, DIRE);
    fill_rect(img, ox + 1, oy + 34, w - 2, 1, BRONZE_DARK);
    stroke_chamfer(img, ox, oy, w, h, 8, BRONZE_DIM, 1);

    // Top bar
    fill_diamond(img, ox + 19, oy + 17, 4, BRONZE_GOLD);
    draw_text(
        img,
        &assets.font,
        "FULCRUM",
        12.5,
        ox + 30,
        oy + 1,
        74,
        32,
        Align::Left,
        TEXT_IVORY,
    );

    // 排位 BP | 迷乱奇境
    fill_chamfer(img, ox + 92, oy + 8, 44, 19, 2, BRONZE_WELL);
    stroke_chamfer(img, ox + 92, oy + 8, 44, 19, 2, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "排位 BP", 9.0, ox + 92, oy + 8, 44, 19, Align::Center, BRONZE_GOLD);

    fill_chamfer(img, ox + 137, oy + 8, 48, 19, 2, BG_OBSIDIAN);
    stroke_chamfer(img, ox + 137, oy + 8, 48, 19, 2, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "迷乱奇境", 9.0, ox + 137, oy + 8, 48, 19, Align::Center, TEXT_ASH);

    // Compact sync indicator when update badge is active
    fill_chamfer(img, ox + 189, oy + 8, 44, 19, 2, RADIANT_WELL);
    stroke_chamfer(img, ox + 189, oy + 8, 44, 19, 2, RADIANT, 1);
    fill_diamond(img, ox + 197, oy + 17, 3, WIN_POS);
    draw_text(img, &assets.font, "直连", 9.0, ox + 203, oy + 8, 28, 19, Align::Left, WIN_POS);

    // Bronze Update Micro-Badge
    fill_chamfer(img, ox + 237, oy + 7, 49, 21, 3, BRONZE_WELL);
    stroke_chamfer(img, ox + 237, oy + 7, 49, 21, 3, BRONZE_GOLD, 1);
    draw_text(
        img,
        &assets.font,
        badge_label,
        9.0,
        ox + 237,
        oy + 7,
        49,
        21,
        Align::Center,
        BRONZE_GOLD,
    );

    // Right controls: [AP][穿透][置顶][重置][▴][×]
    let btns = [
        (290, 26, "AP", false),
        (318, 28, "穿透", false),
        (348, 28, "置顶", true),
        (378, 28, "重置", false),
        (408, 20, "▴", false),
        (430, 20, "×", false),
    ];
    for (bx, bw, lbl, act) in btns {
        fill_chamfer(
            img,
            ox + bx,
            oy + 7,
            bw,
            21,
            2,
            if act { RADIANT_WELL } else { BG_OBSIDIAN },
        );
        stroke_chamfer(
            img,
            ox + bx,
            oy + 7,
            bw,
            21,
            2,
            if act { RADIANT } else { BRONZE_DARK },
            1,
        );
        draw_text(
            img,
            &assets.font,
            lbl,
            10.0,
            ox + bx,
            oy + 7,
            bw,
            21,
            Align::Center,
            if act { WIN_POS } else { TEXT_ASH },
        );
    }

    // Sub-header & winrate balance bar
    fill_chamfer(img, ox + 12, oy + 40, 200, 18, 3, BG_SLATE_1);
    stroke_chamfer(img, ox + 12, oy + 40, 200, 18, 3, BRONZE_DARK, 1);
    draw_text(
        img,
        &assets.font,
        "排位全选 · 自动识别选人与禁选",
        10.0,
        ox + 20,
        oy + 40,
        188,
        18,
        Align::Left,
        TEXT_ASH,
    );

    fill_chamfer(img, ox + 362, oy + 40, 86, 18, 3, RADIANT_WELL);
    stroke_chamfer(img, ox + 362, oy + 40, 86, 18, 3, RADIANT, 1);
    draw_text(img, &assets.font, "己方 · 天辉", 10.0, ox + 362, oy + 40, 86, 18, Align::Center, WIN_POS);

    fill_chamfer(img, ox + 12, oy + 62, 436, 22, 3, BG_SLATE_1);
    stroke_chamfer(img, ox + 12, oy + 62, 436, 22, 3, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "天辉 53.4%", 11.5, ox + 20, oy + 62, 82, 22, Align::Left, WIN_POS);
    draw_text(img, &assets.font, "46.6% 夜魇", 11.5, ox + 358, oy + 62, 82, 22, Align::Right, WIN_NEG);
    fill_rect(img, ox + 104, oy + 71, 134, 5, RADIANT);
    fill_rect(img, ox + 238, oy + 71, 118, 5, DIRE);
    fill_diamond(img, ox + 238, oy + 73, 4, TEXT_IVORY);

    // 5v5 Radiant & Dire portraits
    let rad_heroes = [11u16, 35, 5, 0, 0];
    let dire_heroes = [1u16, 17, 30, 0, 0];
    for i in 0..5 {
        let sx = ox + 12 + (i as i32) * 88;
        if rad_heroes[i] > 0 {
            draw_portrait(img, assets, rad_heroes[i], sx, oy + 92, 83, 47, BRONZE_DIM);
        } else {
            fill_rect(img, sx, oy + 92, 83, 47, BG_EMPTY);
            stroke_rect(img, sx, oy + 92, 83, 47, BRONZE_DARK, 1);
        }
        fill_rect(img, sx, oy + 92, 83, 2, RADIANT);

        if dire_heroes[i] > 0 {
            draw_portrait(img, assets, dire_heroes[i], sx, oy + 148, 83, 47, BRONZE_DIM);
        } else {
            fill_rect(img, sx, oy + 148, 83, 47, BG_EMPTY);
            stroke_rect(img, sx, oy + 148, 83, 47, BRONZE_DARK, 1);
        }
        fill_rect(img, sx, oy + 148, 83, 2, DIRE);
    }

    // Top-5 Pick recommendations preview
    draw_text(
        img,
        &assets.font,
        "己方推荐选用 · 按综合胜率排序",
        11.0,
        ox + 12,
        oy + 206,
        240,
        20,
        Align::Left,
        BRONZE_GOLD,
    );
    let recs = [
        (29u16, "潮汐猎人", "补先手 · 补前排", "+4.2%"),
        (97u16, "马格纳斯", "克敌法 · 搭影魔", "+3.6%"),
        (28u16, "斯拉达", "克风暴之灵 · 补物理", "+2.9%"),
        (86u16, "拉比克", "克巫医 · 补先手", "+2.3%"),
        (7u16, "撼地者", "补先手 · 强爆发", "+1.8%"),
    ];
    for (idx, (hid, name, tags, delta)) in recs.iter().enumerate() {
        let ry = oy + 232 + (idx as i32) * 66;
        fill_chamfer(img, ox + 12, ry, 436, 58, 4, if idx == 0 { BRONZE_WELL } else { BG_SLATE_1 });
        stroke_chamfer(
            img,
            ox + 12,
            ry,
            436,
            58,
            4,
            if idx == 0 { BRONZE_GOLD } else { BRONZE_DARK },
            1,
        );
        draw_portrait(img, assets, *hid, ox + 20, ry + 8, 75, 42, BRONZE_DIM);
        draw_text(img, &assets.font, name, 13.0, ox + 104, ry + 8, 140, 22, Align::Left, TEXT_IVORY);
        draw_text(img, &assets.font, tags, 10.5, ox + 104, ry + 32, 180, 18, Align::Left, TEXT_ASH);
        draw_text(img, &assets.font, delta, 13.5, ox + 360, ry + 16, 76, 26, Align::Right, WIN_POS);
    }

    // Footer
    fill_rect(img, ox + 1, oy + h - 28, w - 2, 1, BRONZE_DARK);
    draw_text(
        img,
        &assets.font,
        "Alt+B 显隐 · 点击顶栏青铜微标一键原地更新",
        10.0,
        ox + 12,
        oy + h - 26,
        340,
        24,
        Align::Left,
        TEXT_ASH,
    );
    draw_text(
        img,
        &assets.font,
        &format!("v{}", fulcrum::core::updater::CURRENT_VERSION),
        10.0,
        ox + w - 70,
        oy + h - 26,
        58,
        24,
        Align::Right,
        TEXT_IRON,
    );
}

fn render_tool_drawer_with_update_bar(
    img: &mut RgbaImage,
    assets: &Assets,
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    ox: i32,
    oy: i32,
) {
    // Scrim overlay
    for y in (oy + 34)..(oy + 619) {
        for x in (ox + 1)..(ox + 359) {
            blend_px(img, x, y, Rgba([7, 9, 12, 188]), 1.0);
        }
    }

    // Drawer panel
    let px = ox + 10;
    let py = oy + 42;
    let pw = 340;
    let ph = 536;
    fill_chamfer(img, px, py, pw, ph, 6, BG_OBSIDIAN);
    stroke_chamfer(img, px, py, pw, ph, 6, BRONZE_GOLD, 1);

    draw_text(
        img,
        &assets.font,
        "工具箱 · 补录与设置",
        11.5,
        px + 10,
        py + 8,
        170,
        20,
        Align::Left,
        BRONZE_GOLD,
    );

    // Quick settings buttons
    fill_chamfer(img, px + pw - 156, py + 8, 72, 20, 2, BRONZE_WELL);
    stroke_chamfer(img, px + pw - 156, py + 8, 72, 20, 2, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "难度 木偶王", 10.0, px + pw - 156, py + 8, 72, 20, Align::Center, BRONZE_GOLD);

    fill_chamfer(img, px + pw - 80, py + 8, 70, 20, 2, BG_SLATE_2);
    stroke_chamfer(img, px + pw - 80, py + 8, 70, 20, 2, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "刷新目录", 10.0, px + pw - 80, py + 8, 70, 20, Align::Center, TEXT_IVORY);

    // Section tabs
    let sw = (pw - 28) / 3;
    for (idx, (lbl, act)) in [("补录纪念品", true), ("补录强化", false), ("已解锁英雄", false)]
        .iter()
        .enumerate()
    {
        let tx = px + 10 + (idx as i32) * (sw + 4);
        fill_chamfer(img, tx, py + 36, sw, 22, 3, if *act { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer(img, tx, py + 36, sw, 22, 3, if *act { BRONZE_GOLD } else { BRONZE_DARK }, 1);
        draw_text(
            img,
            &assets.font,
            lbl,
            10.0,
            tx,
            py + 36,
            sw,
            22,
            Align::Center,
            if *act { BRONZE_GOLD } else { TEXT_ASH },
        );
    }

    // Souvenir grid preview (leaves room for bottom version & update bar)
    let body_w = pw - 20;
    let cell_w = (body_w - 6) / 2;
    let cell_h = 28;
    let mut entries: Vec<_> = db
        .catalog
        .souvenirs
        .iter()
        .filter(|s| s.hero_id.is_none() || s.hero_id == tracker.hero_id)
        .take(24)
        .collect();
    entries.truncate(24);
    for (i, s) in entries.iter().enumerate() {
        let col = (i % 2) as i32;
        let row = (i / 2) as i32;
        let cx = px + 10 + col * (cell_w + 6);
        let cy = py + 66 + row * (cell_h + 5);
        if cy + cell_h > py + ph - 40 {
            break;
        }
        fill_chamfer(img, cx, cy, cell_w, cell_h, 3, BG_SLATE_1);
        stroke_chamfer(img, cx, cy, cell_w, cell_h, 3, BRONZE_DARK, 1);
        draw_icon_or_emblem(img, assets, Some(s.icon_id), cx + 4, cy + 4, 20, 20, BRONZE_DIM);
        draw_text(
            img,
            &assets.font,
            &trunc(&s.zh_name, 7),
            10.0,
            cx + 28,
            cy,
            cell_w - 34,
            cell_h,
            Align::Left,
            TEXT_IVORY,
        );
    }

    // Bottom Version & Check Update Bar inside ToolDrawer
    let bar_y = py + ph - 36;
    fill_rect(img, px + 10, bar_y, pw - 20, 1, BRONZE_DARK);
    let ver_txt = format!("当前 v{} · 新版 v0.2.1", fulcrum::core::updater::CURRENT_VERSION);
    draw_text(
        img,
        &assets.font,
        &ver_txt,
        10.5,
        px + 10,
        bar_y + 6,
        220,
        24,
        Align::Left,
        TEXT_IVORY,
    );
    let btn_x = px + pw - 86;
    fill_chamfer(img, btn_x, bar_y + 7, 76, 22, 3, BRONZE_WELL);
    stroke_chamfer(img, btn_x, bar_y + 7, 76, 22, 3, BRONZE_GOLD, 1);
    draw_text(
        img,
        &assets.font,
        "立即更新",
        10.5,
        btn_x,
        bar_y + 7,
        76,
        22,
        Align::Center,
        BRONZE_GOLD,
    );
}

/// Draw the new 《迷乱奇境》 dark-theatre shell with shared Mode 1 forged-iron top bar,
/// burgundy valance, weathered-brass double-line border, 4 corner rivets, and layered alpha.
fn draw_v21_rpg_shell(
    img: &mut RgbaImage,
    assets: &Assets,
    ox: i32,
    oy: i32,
    status_txt: &str,
    status_col: Rgba<u8>,
    alpha: fulcrum::core::model::SurfaceAlphaProfile,
    click_through: bool,
) {
    fill_chamfer(img, ox, oy, 360, 620, 8, with_alpha_u8(VELVET_BG, alpha.bg_alpha));
    // Shared Mode 1 forged-iron top bar
    fill_rect(img, ox + 1, oy + 1, 358, 33, with_alpha_u8(BG_SLATE_1, alpha.card_alpha));
    // Burgundy theatre valance beneath top bar
    fill_rect(img, ox + 1, oy + 34, 358, 3, with_alpha_u8(BURGUNDY_DRAPE, alpha.well_alpha));
    fill_rect(img, ox + 1, oy + 34, 358, 1, with_alpha_u8(BRONZE_DARK, alpha.border_alpha));
    fill_rect(img, ox + 1, oy + 37, 358, 1, with_alpha_u8(BRASS_DIM, alpha.border_alpha * 0.75));
    // Weathered-brass double-line border + 4 corner rivets
    stroke_chamfer(img, ox, oy, 360, 620, 8, with_alpha_u8(BRASS_GOLD, alpha.border_alpha), 1);
    stroke_chamfer(img, ox + 3, oy + 3, 354, 614, 6, with_alpha_u8(BRASS_DIM, alpha.border_alpha * 0.55), 1);
    for (rx, ry) in [
        (ox + 7, oy + 42),
        (ox + 352, oy + 42),
        (ox + 7, oy + 612),
        (ox + 352, oy + 612),
    ] {
        fill_diamond(img, rx, ry, 2, with_alpha_u8(BRASS_GOLD, alpha.border_alpha));
    }

    // Brand + [排位 BP | 迷乱奇境]
    fill_diamond(img, ox + 10, oy + 17, 3, BRONZE_GOLD);
    draw_text(img, &assets.font, "FULCRUM", 10.0, ox + 16, oy, 50, 34, Align::Left, PARCHMENT_IVORY);

    fill_chamfer(img, ox + 68, oy + 7, 42, 20, 2, with_alpha_u8(BG_OBSIDIAN, alpha.card_alpha));
    stroke_chamfer(img, ox + 68, oy + 7, 42, 20, 2, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "排位 BP", 8.5, ox + 68, oy + 7, 42, 20, Align::Center, WARM_ASH);

    fill_chamfer(img, ox + 111, oy + 7, 46, 20, 2, with_alpha_u8(BRONZE_WELL, alpha.well_alpha));
    stroke_chamfer(img, ox + 111, oy + 7, 46, 20, 2, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "迷乱奇境", 8.5, ox + 111, oy + 7, 46, 20, Align::Center, BRONZE_GOLD);

    fill_diamond(img, ox + 163, oy + 17, 3, status_col);
    draw_text(img, &assets.font, status_txt, 8.5, ox + 169, oy, 40, 34, Align::Left, WARM_ASH);

    // Right controls: [⚙][穿透][置顶][重置][▴][×]
    let btns = [
        (210, 20, "", false),
        (232, 26, "穿透", click_through),
        (260, 26, "置顶", true),
        (288, 26, "重置", false),
        (316, 18, "▴", false),
        (336, 18, "×", false),
    ];
    for (bx, bw, lbl, act) in btns {
        fill_chamfer(
            img,
            ox + bx,
            oy + 7,
            bw,
            20,
            2,
            with_alpha_u8(if act { BRONZE_WELL } else { BG_SLATE_2 }, alpha.card_alpha),
        );
        stroke_chamfer(img, ox + bx, oy + 7, bw, 20, 2, if act { BRONZE_GOLD } else { BRONZE_DARK }, 1);
        if lbl.is_empty() {
            for dy in [-4, 0, 4] {
                fill_rect(img, ox + bx + 5, oy + 17 + dy, 10, 1, PARCHMENT_IVORY);
            }
        } else {
            draw_text(
                img,
                &assets.font,
                lbl,
                8.5,
                ox + bx,
                oy + 7,
                bw,
                20,
                Align::Center,
                if act { BRONZE_GOLD } else { PARCHMENT_IVORY },
            );
        }
    }

    // Footer
    fill_rect(img, ox + 1, oy + 592, 358, 27, with_alpha_u8(VELVET_CARD_1, alpha.card_alpha));
    fill_rect(img, ox + 1, oy + 592, 358, 1, BRASS_DARK);
    let (f_dot, f_txt) = if click_through {
        (BRASS_GOLD, "鼠标穿透已开 · Alt+T 恢复可点")
    } else {
        (EMERALD_FG, "对局已连 · 识图就绪")
    };
    fill_diamond(img, ox + 14, oy + 605, 3, f_dot);
    draw_text(img, &assets.font, f_txt, 9.5, ox + 22, oy + 592, 236, 27, Align::Left, if click_through { BRASS_GOLD } else { WARM_ASH });
    fill_chamfer(img, ox + 270, oy + 596, 80, 19, 2, with_alpha_u8(VELVET_CARD_2, alpha.card_alpha));
    stroke_chamfer(img, ox + 270, oy + 596, 80, 19, 2, BRASS_DIM, 1);
    draw_text(img, &assets.font, "Alt+R 重扫", 9.5, ox + 270, oy + 596, 80, 19, Align::Center, BRASS_GOLD);
}

fn draw_v21_gsi_banner(
    img: &mut RgbaImage,
    assets: &Assets,
    x: i32,
    y: i32,
    w: i32,
    is_rpg: bool,
) {
    let bg = if is_rpg { BURGUNDY_DRAPE } else { BRONZE_WELL };
    let bdr = if is_rpg { BRASS_GOLD } else { BRONZE_GOLD };
    fill_chamfer(img, x, y, w, 24, 3, bg);
    stroke_chamfer(img, x, y, w, 24, 3, bdr, 1);
    let hint = if is_rpg {
        "未检测到 -gamestateintegration · 自动读金与装备"
    } else {
        "Steam 启动选项添加 -gamestateintegration 即可自动同步选人"
    };
    draw_text(img, &assets.font, hint, 9.5, x + 8, y, w - 74, 24, Align::Left, PARCHMENT_IVORY);
    let bx = x + w - 62;
    fill_chamfer(img, bx, y + 3, 56, 18, 2, if is_rpg { VELVET_CARD_2 } else { BG_SLATE_2 });
    stroke_chamfer(img, bx, y + 3, 56, 18, 2, bdr, 1);
    draw_text(img, &assets.font, "复制参数", 9.0, bx, y + 3, 56, 18, Align::Center, bdr);
}

fn render_v21_panel1_bp(img: &mut RgbaImage, assets: &Assets, ox: i32, oy: i32) {
    let w = 460;
    let h = 600;
    fill_chamfer(img, ox, oy, w, h, 8, BG_OBSIDIAN);
    fill_rect(img, ox + 1, oy + 1, w - 2, 33, BG_SLATE_1);
    fill_rect(img, ox + 9, oy + 1, (w - 18) / 2, 2, RADIANT);
    fill_rect(img, ox + 9 + (w - 18) / 2, oy + 1, (w - 18) / 2, 2, DIRE);
    fill_rect(img, ox + 1, oy + 34, w - 2, 1, BRONZE_DARK);
    stroke_chamfer(img, ox, oy, w, h, 8, BRONZE_DIM, 1);

    // Unified top bar
    fill_diamond(img, ox + 17, oy + 17, 4, BRONZE_GOLD);
    draw_text(img, &assets.font, "FULCRUM", 11.5, ox + 26, oy + 1, 64, 32, Align::Left, TEXT_IVORY);

    fill_chamfer(img, ox + 92, oy + 7, 44, 20, 2, BRONZE_WELL);
    stroke_chamfer(img, ox + 92, oy + 7, 44, 20, 2, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "排位 BP", 9.0, ox + 92, oy + 7, 44, 20, Align::Center, BRONZE_GOLD);

    fill_chamfer(img, ox + 137, oy + 7, 48, 20, 2, BG_OBSIDIAN);
    stroke_chamfer(img, ox + 137, oy + 7, 48, 20, 2, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "迷乱奇境", 9.0, ox + 137, oy + 7, 48, 20, Align::Center, TEXT_ASH);

    fill_chamfer(img, ox + 189, oy + 7, 96, 20, 2, BG_SLATE_2);
    stroke_chamfer(img, ox + 189, oy + 7, 96, 20, 2, BRONZE_DARK, 1);
    fill_diamond(img, ox + 198, oy + 17, 3, TEXT_IRON);
    draw_text(img, &assets.font, "等待选人", 9.0, ox + 205, oy + 7, 74, 20, Align::Left, TEXT_ASH);

    for (bx, bw, lbl, act) in [
        (290, 26, "AP", false),
        (318, 28, "穿透", false),
        (348, 28, "置顶", true),
        (378, 28, "重置", false),
        (408, 20, "▴", false),
        (430, 20, "×", false),
    ] {
        fill_chamfer(img, ox + bx, oy + 7, bw, 20, 2, if act { RADIANT_WELL } else { BG_OBSIDIAN });
        stroke_chamfer(img, ox + bx, oy + 7, bw, 20, 2, if act { RADIANT } else { BRONZE_DARK }, 1);
        draw_text(img, &assets.font, lbl, 9.0, ox + bx, oy + 7, bw, 20, Align::Center, if act { RADIANT } else { TEXT_ASH });
    }

    // Balance bar
    fill_chamfer(img, ox + 12, oy + 42, 436, 36, 4, BG_SLATE_1);
    stroke_chamfer(img, ox + 12, oy + 42, 436, 36, 4, BRONZE_DARK, 1);
    draw_text(img, &assets.font, "天辉预测 51.8%", 12.0, ox + 22, oy + 42, 130, 36, Align::Left, WIN_POS);
    draw_text(img, &assets.font, "均势对局 · 缺硬先手", 10.5, ox + 145, oy + 42, 170, 36, Align::Center, TEXT_ASH);
    draw_text(img, &assets.font, "夜魇预测 48.2%", 12.0, ox + 308, oy + 42, 130, 36, Align::Right, WIN_NEG);

    // Radiant & Dire slots
    let rad_heroes = [1u16, 11, 5, 0, 0];
    let dire_heroes = [17u16, 6, 35, 0, 0];
    for i in 0..5 {
        let sx = ox + 12 + (i as i32) * 88;
        if rad_heroes[i] > 0 {
            draw_portrait(img, assets, rad_heroes[i], sx, oy + 86, 82, 46, RADIANT);
        } else {
            fill_chamfer(img, sx, oy + 86, 82, 46, 3, BG_EMPTY);
            stroke_chamfer(img, sx, oy + 86, 82, 46, 3, BRONZE_DARK, 1);
            draw_text(img, &assets.font, "待选", 10.0, sx, oy + 86, 82, 46, Align::Center, TEXT_IRON);
        }
        if dire_heroes[i] > 0 {
            draw_portrait(img, assets, dire_heroes[i], sx, oy + 140, 82, 46, DIRE);
        } else {
            fill_chamfer(img, sx, oy + 140, 82, 46, 3, BG_EMPTY);
            stroke_chamfer(img, sx, oy + 140, 82, 46, 3, BRONZE_DARK, 1);
            draw_text(img, &assets.font, "待选", 10.0, sx, oy + 140, 82, 46, Align::Center, TEXT_IRON);
        }
    }

    // Filter row with ★ 常用
    draw_text(img, &assets.font, "己方推荐选用", 11.0, ox + 12, oy + 196, 260, 22, Align::Left, BRONZE_GOLD);
    fill_chamfer(img, ox + 382, oy + 196, 66, 20, 3, BRONZE_WELL);
    stroke_chamfer(img, ox + 382, oy + 196, 66, 20, 3, BRONZE_GOLD, 1);
    draw_text(img, &assets.font, "★ 常用", 9.5, ox + 382, oy + 196, 66, 20, Align::Center, BRONZE_GOLD);

    let recs = [
        (28u16, "斯拉达", "克风暴之灵 · 补物理", "+3.8%"),
        (29u16, "潮汐猎人", "补先手 · 补前排", "+3.2%"),
        (97u16, "马格纳斯", "克卓尔游侠 · 常用英雄", "+2.9%"),
        (86u16, "拉比克", "克狙击手 · 补先手", "+2.3%"),
        (128u16, "电炎绝手", "补爆发 · 搭影魔", "+1.9%"),
    ];
    for (idx, (hid, name, tags, delta)) in recs.iter().enumerate() {
        let ry = oy + 224 + (idx as i32) * 62;
        fill_chamfer(img, ox + 12, ry, 436, 56, 4, if idx == 0 { BRONZE_WELL } else { BG_SLATE_1 });
        stroke_chamfer(img, ox + 12, ry, 436, 56, 4, if idx == 0 { BRONZE_GOLD } else { BRONZE_DARK }, 1);
        draw_portrait(img, assets, *hid, ox + 20, ry + 7, 74, 42, BRONZE_DIM);
        draw_text(img, &assets.font, name, 12.5, ox + 104, ry + 7, 150, 22, Align::Left, TEXT_IVORY);
        draw_text(img, &assets.font, tags, 10.0, ox + 104, ry + 30, 220, 18, Align::Left, TEXT_ASH);
        draw_text(img, &assets.font, delta, 13.0, ox + 372, ry + 15, 66, 24, Align::Right, WIN_POS);
    }

    // Unified GSI launch-option banner above footer
    draw_v21_gsi_banner(img, assets, ox + 12, oy + 538, 436, false);

    // Footer
    fill_rect(img, ox + 1, oy + 568, w - 2, 31, BG_SLATE_1);
    fill_rect(img, ox + 1, oy + 568, w - 2, 1, BRONZE_DARK);
    draw_text(img, &assets.font, "OpenDota 高分局数据 · Alt+B 显隐 · Alt+T 穿透", 10.0, ox + 14, oy + 568, 430, 31, Align::Left, TEXT_ASH);
}

fn render_v21_panel2_hero_pick(img: &mut RgbaImage, assets: &Assets, db: &RpgCatalogDb, ox: i32, oy: i32) {
    let alpha = fulcrum::core::model::OpacityPreset::Standard.surface_alphas(false, false);
    draw_v21_rpg_shell(img, assets, ox, oy, "选人", BRASS_GOLD, alpha, false);
    let pad = 10;
    let cw = 340;

    // Row 1: Burgundy 木偶王 seal + Only Unlocked + Manage Pool
    fill_chamfer(img, ox + pad, oy + 42, 100, 22, 3, BURGUNDY_DRAPE);
    stroke_chamfer(img, ox + pad, oy + 42, 100, 22, 3, BURGUNDY_BORDER, 1);
    draw_text(img, &assets.font, "难度 · 木偶王", 10.0, ox + pad, oy + 42, 100, 22, Align::Center, BRASS_GOLD);

    fill_chamfer(img, ox + pad + 106, oy + 42, 90, 22, 3, BRASS_WELL);
    stroke_chamfer(img, ox + pad + 106, oy + 42, 90, 22, 3, BRASS_GOLD, 1);
    draw_text(img, &assets.font, "只看已解锁", 10.0, ox + pad + 106, oy + 42, 90, 22, Align::Center, BRASS_GOLD);

    fill_chamfer(img, ox + pad + cw - 86, oy + 42, 86, 22, 3, VELVET_CARD_2);
    stroke_chamfer(img, ox + pad + cw - 86, oy + 42, 86, 22, 3, BRASS_DARK, 1);
    draw_text(img, &assets.font, "管理英雄池", 10.0, ox + pad + cw - 86, oy + 42, 86, 22, Align::Center, PARCHMENT_IVORY);

    // Ally slots
    draw_portrait(img, assets, 5, ox + pad, oy + 70, 46, 26, EMERALD_BORDER);
    for i in 1..3 {
        let ax = ox + pad + i * 52;
        fill_chamfer(img, ax, oy + 70, 46, 26, 3, VELVET_EMPTY);
        stroke_chamfer(img, ax, oy + 70, 46, 26, 3, BRASS_DARK, 1);
        draw_text(img, &assets.font, &format!("队友{}", i + 1), 9.5, ax, oy + 70, 46, 26, Align::Center, WARM_IRON);
    }
    draw_text(img, &assets.font, "队伍缺前排抗伤", 10.0, ox + pad + 162, oy + 70, cw - 162, 26, Align::Left, WARM_ASH);

    let unlocked: HashSet<u16> = db
        .catalog
        .heroes
        .iter()
        .filter(|h| h.default_unlocked)
        .map(|h| h.hero_id)
        .collect();
    let recs = recommend_rpg_heroes(db, &unlocked, &[5], 5, 4);
    for (idx, rec) in recs.iter().enumerate() {
        let cy = oy + 104 + (idx as i32) * 108;
        let is_top = idx == 0;
        fill_chamfer(img, ox + pad, cy, cw, 100, 5, if is_top { BRASS_WELL } else { VELVET_CARD_1 });
        stroke_chamfer(img, ox + pad, cy, cw, 100, 5, if is_top { BRASS_GOLD } else { BRASS_DIM }, 1);
        if is_top {
            stroke_chamfer(img, ox + pad + 2, cy + 2, cw - 4, 96, 4, BRASS_DIM, 1);
        }

        draw_portrait(img, assets, rec.hero_id, ox + pad + 8, cy + 10, 72, 40, if is_top { BRASS_GOLD } else { BRASS_DIM });
        fill_chamfer(img, ox + pad + 86, cy + 10, 34, 17, 2, if is_top { BURGUNDY_DRAPE } else { VELVET_CARD_2 });
        stroke_chamfer(img, ox + pad + 86, cy + 10, 34, 17, 2, if is_top { BRASS_GOLD } else { BRASS_DIM }, 1);
        draw_text(img, &assets.font, &rec.badge, 9.5, ox + pad + 86, cy + 10, 34, 17, Align::Center, if is_top { BRASS_GOLD } else { WARM_ASH });

        draw_text(img, &assets.font, &trunc(&rec.zh_name, 6), 13.0, ox + pad + 126, cy + 8, 130, 20, Align::Left, PARCHMENT_IVORY);
        draw_text(img, &assets.font, &format!("{:.1}%", rec.d5_winrate * 100.0), 12.0, ox + pad + cw - 66, cy + 8, 58, 20, Align::Right, EMERALD_FG);

        let top_arch = db.archetypes_for_hero(rec.hero_id).into_iter().next();
        let sub = top_arch
            .map(|a| format!("{} · {}", rec.short_reason, trunc(&a.zh_name, 7)))
            .unwrap_or_else(|| rec.short_reason.clone());
        draw_text(img, &assets.font, &sub, 10.5, ox + pad + 86, cy + 32, cw - 94, 17, Align::Left, WARM_ASH);

        draw_text(img, &assets.font, "六格出装", 9.5, ox + pad + 8, cy + 66, 46, 18, Align::Left, WARM_IRON);
        if let Some(a) = top_arch {
            for (si, slot) in a.build_slots.iter().take(6).enumerate() {
                let iid = db.item(&slot.final_item).map(|d| d.icon_id);
                draw_icon_or_emblem(img, assets, iid, ox + pad + 58 + (si as i32) * 27, cy + 66, 21, 16, BRASS_DIM);
            }
        }
    }

    // Unified GSI launch-option banner above footer
    draw_v21_gsi_banner(img, assets, ox + pad, oy + 562, cw, true);
}

fn render_v21_rpg_shop(
    img: &mut RgbaImage,
    assets: &Assets,
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    res: &ShopSolveV2Result,
    ox: i32,
    oy: i32,
    alpha: fulcrum::core::model::SurfaceAlphaProfile,
    click_through: bool,
) {
    draw_v21_rpg_shell(img, assets, ox, oy, "已连", EMERALD_FG, alpha, click_through);

    let pad = 10;
    let cw = 340;

    // Hero & Route Header (velvet card + burgundy 木偶王 seal)
    fill_rect(img, ox + 1, oy + 38, 358, 52, with_alpha_u8(VELVET_CARD_1, alpha.card_alpha));
    fill_rect(img, ox + 1, oy + 90, 358, 1, BRASS_DARK);
    if let Some(hid) = tracker.hero_id {
        draw_portrait(img, assets, hid, ox + pad, oy + 45, 64, 36, BRASS_GOLD);
    }
    let hero_zh = tracker
        .hero_id
        .and_then(|id| db.hero(id))
        .map(|h| h.zh_name.as_str())
        .unwrap_or("森海飞霞");
    draw_text(
        img,
        &assets.font,
        &format!("{} · 第{}回合", hero_zh, tracker.round.max(1)),
        12.5,
        ox + pad + 72,
        oy + 41,
        132,
        20,
        Align::Left,
        PARCHMENT_IVORY,
    );
    // Deep burgundy 木偶王 difficulty seal
    fill_chamfer(img, ox + pad + 200, oy + 43, 46, 17, 2, with_alpha_u8(BURGUNDY_DRAPE, alpha.well_alpha));
    stroke_chamfer(img, ox + pad + 200, oy + 43, 46, 17, 2, BURGUNDY_BORDER, 1);
    draw_text(img, &assets.font, "木偶王", 9.0, ox + pad + 200, oy + 43, 46, 17, Align::Center, BRASS_GOLD);

    draw_text(
        img,
        &assets.font,
        &format!("{} 金", format_commas(res.effective_gold)),
        13.5,
        ox + pad + cw - 88,
        oy + 40,
        88,
        22,
        Align::Right,
        BRASS_GOLD,
    );

    let arch = tracker.active_archetype_id().and_then(|id| db.archetype(id));
    let arch_name = arch.map(|a| a.zh_name.as_str()).unwrap_or("弹射暴击流");
    draw_text(img, &assets.font, &format!("路线 · {}", trunc(arch_name, 8)), 10.0, ox + pad + 72, oy + 65, 160, 18, Align::Left, BRASS_GOLD);
    fill_chamfer(img, ox + pad + cw - 52, oy + 65, 52, 18, 2, with_alpha_u8(VELVET_CARD_2, alpha.card_alpha));
    stroke_chamfer(img, ox + pad + cw - 52, oy + 65, 52, 18, 2, BRASS_DIM, 1);
    draw_text(img, &assets.font, "换路线", 9.0, ox + pad + cw - 52, oy + 65, 52, 18, Align::Center, WARM_ASH);

    // Shop Decision Header
    draw_text(img, &assets.font, "商店决策 · 推荐购买顺序", 11.0, ox + pad, oy + 96, 210, 20, Align::Left, BRASS_GOLD);
    let rhint = format!("买后余 {} 金", format_commas(res.remaining_gold));
    draw_text(img, &assets.font, &rhint, 10.0, ox + pad + cw - 115, oy + 96, 115, 20, Align::Right, WARM_ASH);

    let mut y = oy + 118;
    for act in res.actions.iter().take(5) {
        let is_trap = matches!(act.kind, LiveActionKind::AvoidTrap);
        let is_emerald = matches!(act.kind, LiveActionKind::FinishNow | LiveActionKind::FlashDealBuy);
        let is_aug = matches!(act.kind, LiveActionKind::BuyAugment);
        let (card_bg, bdr, b_bg, b_fg) = if is_trap {
            (ELDRITCH_FILL, ELDRITCH_BORDER, ELDRITCH_FILL, ELDRITCH_FG)
        } else if is_emerald {
            (EMERALD_FILL, EMERALD_BORDER, EMERALD_FILL, EMERALD_FG)
        } else if is_aug {
            (AUG_PURPLE_WELL, AUG_PURPLE_BORDER, AUG_PURPLE_WELL, BRASS_GOLD)
        } else {
            (VELVET_CARD_2, BRASS_DIM, BRASS_WELL, BRASS_GOLD)
        };
        let row_h = 46;
        fill_chamfer(img, ox + pad, y, cw, row_h, 4, with_alpha_u8(card_bg, alpha.card_alpha));
        stroke_chamfer(img, ox + pad, y, cw, row_h, 4, with_alpha_u8(bdr, alpha.border_alpha), 1);

        draw_icon_or_emblem(img, assets, act.icon_id, ox + pad + 7, y + 9, 36, 28, bdr);
        let bw = (act.badge_text.chars().count() as i32 * 10 + 12).clamp(38, 66);
        fill_chamfer(img, ox + pad + 49, y + 6, bw, 17, 2, with_alpha_u8(b_bg, alpha.well_alpha));
        stroke_chamfer(img, ox + pad + 49, y + 6, bw, 17, 2, bdr, 1);
        draw_text(img, &assets.font, &act.badge_text, 9.5, ox + pad + 49, y + 6, bw, 17, Align::Center, b_fg);

        let title_w = if act.price.is_some() { 136 } else { 172 };
        draw_text(img, &assets.font, &trunc(&act.title, 13), 11.0, ox + pad + 54 + bw, y + 5, title_w, 19, Align::Left, PARCHMENT_IVORY);
        let sub = format!("{} · {}", act.location_hint, act.short_reason);
        draw_text(img, &assets.font, &trunc(&sub, 16), 9.5, ox + pad + 49, y + 25, 196, 16, Align::Left, WARM_ASH);

        if let Some(price) = act.price {
            draw_text(
                img,
                &assets.font,
                &format!("{} 金", format_commas(price)),
                10.5,
                ox + pad + cw - 78,
                y + 6,
                70,
                18,
                Align::Right,
                if is_trap { ELDRITCH_FG } else { BRASS_GOLD },
            );
        }
        if act.has_discount && !is_trap {
            fill_chamfer(img, ox + pad + cw - 48, y + 25, 42, 15, 2, with_alpha_u8(EMERALD_FILL, alpha.well_alpha));
            stroke_chamfer(img, ox + pad + cw - 48, y + 25, 42, 15, 2, EMERALD_BORDER, 1);
            draw_text(img, &assets.font, "-20%", 8.5, ox + pad + cw - 48, y + 25, 42, 15, Align::Center, EMERALD_FG);
        } else if matches!(act.affix_polarity, AffixPolarity::Positive(_)) && !is_trap {
            fill_chamfer(img, ox + pad + cw - 48, y + 25, 42, 15, 2, with_alpha_u8(AUG_PURPLE_WELL, alpha.well_alpha));
            stroke_chamfer(img, ox + pad + cw - 48, y + 25, 42, 15, 2, AUG_PURPLE_BORDER, 1);
            draw_text(img, &assets.font, "强化", 8.5, ox + pad + cw - 48, y + 25, 42, 15, Align::Center, BRASS_GOLD);
        } else if is_trap {
            fill_chamfer(img, ox + pad + cw - 48, y + 25, 42, 15, 2, with_alpha_u8(ELDRITCH_FILL, alpha.well_alpha));
            stroke_chamfer(img, ox + pad + cw - 48, y + 25, 42, 15, 2, ELDRITCH_BORDER, 1);
            draw_text(img, &assets.font, "邪异", 8.5, ox + pad + cw - 48, y + 25, 42, 15, Align::Center, ELDRITCH_FG);
        }
        y += row_h + 5;
    }

    // 6-slot build chassis (y = 398..586)
    fill_rect(img, ox + pad, oy + 398, cw, 1, BRASS_DARK);
    draw_text(img, &assets.font, "六格出装方案 · 点击查看合成配方", 10.0, ox + pad, oy + 402, cw, 18, Align::Left, WARM_ASH);
    if let Some(a) = arch {
        let slots = db.compute_build_slots_progress(a, tracker.round.max(1), &tracker.owned_items);
        let cell_w = (cw - 15) / 6;
        for (i, s) in slots.iter().take(6).enumerate() {
            let cx = ox + pad + (i as i32) * (cell_w + 3);
            let cy = oy + 422;
            let done = matches!(s.stage, SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady);
            let is_focus = i == 2;
            fill_chamfer(
                img,
                cx,
                cy,
                cell_w,
                70,
                3,
                with_alpha_u8(if done { EMERALD_FILL } else if is_focus { BRASS_WELL } else { VELVET_CARD_2 }, alpha.card_alpha),
            );
            stroke_chamfer(
                img,
                cx,
                cy,
                cell_w,
                70,
                3,
                if done { EMERALD_BORDER } else if is_focus { BRASS_GOLD } else { BRASS_DARK },
                1,
            );
            let iid = db.item(&s.active_target_item_id).map(|d| d.icon_id);
            draw_icon_or_emblem(img, assets, iid, cx + (cell_w - 36) / 2, cy + 5, 36, 28, if is_focus { BRASS_GOLD } else { BRASS_DIM });
            let iname = db
                .item(&s.active_target_item_id)
                .map(|d| trunc(&d.zh_name, 3))
                .unwrap_or_else(|| "装备".into());
            draw_text(img, &assets.font, &iname, 9.0, cx + 1, cy + 36, cell_w - 2, 15, Align::Center, PARCHMENT_IVORY);
            let st_txt = if done { "已成" } else if is_focus { "当前" } else { s.role.zh_label() };
            draw_text(img, &assets.font, st_txt, 8.5, cx + 1, cy + 52, cell_w - 2, 14, Align::Center, if done { EMERALD_FG } else if is_focus { BRASS_GOLD } else { WARM_IRON });
        }

        // Skill priority strip
        draw_text(img, &assets.font, &format!("加点顺序 · {}", a.skill_summary), 9.5, ox + pad, oy + 502, cw, 18, Align::Left, WARM_ASH);
        let keys = ["Q", "W", "E", "R"];
        let bw = (cw - 12) / 4;
        for i in 0..4 {
            let bx = ox + pad + (i as i32) * (bw + 4);
            let is_next = i == 0;
            fill_chamfer(img, bx, oy + 524, bw, 38, 3, with_alpha_u8(if is_next { BRASS_WELL } else { VELVET_CARD_2 }, alpha.card_alpha));
            stroke_chamfer(img, bx, oy + 524, bw, 38, 3, if is_next { BRASS_GOLD } else { BRASS_DARK }, 1);
            let aid = a.ability_icon_ids.get(i).copied().filter(|&v| v > 0);
            draw_icon_or_emblem(img, assets, aid, bx + 4, oy + 530, 26, 26, if is_next { BRASS_GOLD } else { BRASS_DIM });
            let aname = a.ability_zh_names.get(i).map(|s| trunc(s, 4)).unwrap_or_else(|| keys[i].into());
            draw_text(img, &assets.font, &aname, 9.0, bx + 32, oy + 527, bw - 34, 16, Align::Left, if is_next { BRASS_GOLD } else { PARCHMENT_IVORY });
            draw_text(img, &assets.font, if is_next { "优先升级" } else { keys[i] }, 8.5, bx + 32, oy + 544, bw - 34, 15, Align::Left, if is_next { EMERALD_FG } else { WARM_IRON });
        }
    }
}

/// Pure-Rust 2x2 verification collage (`<= 1800px`) for Fulcrum v2.1 visual & official copy review:
/// Panel 1: 排位 BP (official hero names + `-gamestateintegration` banner + unified top bar)
/// Panel 2: 迷乱奇境 开局选人态 (velvet/burgundy/brass visual + 木偶王 + GSI banner)
/// Panel 3: 迷乱奇境 局内商店与强化决策态 (real icons + 100% official copy)
/// Panel 4: 真半透明鼠标穿透实景叠合预览 (`Translucent` alpha composited over live game capture)
pub fn cmd_verify_v21(root: &Path, args: &[String]) -> Result<(), String> {
    let mut out_path = PathBuf::from("/Users/rin/.rin/work/fulcrum/v21_style_and_copy_verify.png");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" {
            if let Some(p) = args.get(i + 1) {
                out_path = PathBuf::from(p);
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create dir: {e}"))?;
    }

    let assets = Assets::load(root)?;
    let cat_bytes = fs::read(root.join("assets").join("rpg_catalog.json"))
        .map_err(|e| format!("read rpg_catalog.json: {e}"))?;
    let db = RpgCatalogDb::from_json(&cat_bytes)?;

    // Build realistic Hoodwink shop decision via real `solve_shop_v2`
    let mut tracker = BuildTracker::new();
    tracker.set_hero(123, &db); // 森海飞霞
    tracker.round = 4;
    tracker.gold = 1206;
    tracker.owned_items = vec!["item_power_treads".into()];

    let dummy_rect = fulcrum::core::vision::PixelRect { x: 0, y: 0, w: 120, h: 60 };
    let board = ShopBoardObservation {
        columns: vec![
            ShopColumnObs {
                col_idx: 0,
                header_rect: dummy_rect,
                pin_rect: dummy_rect,
                is_pinned: false,
                item_id: Some("item_dragon_lance".into()),
                icon_confidence: 0.97,
                total_price: Some(1900),
                price_confidence: 0.97,
                components: vec![
                    ShopComponentObs {
                        col_idx: 0,
                        row_idx: 0,
                        kind: fulcrum::core::rpg::shop_solver::ComponentCardKind::Affixed,
                        card_rect: dummy_rect,
                        item_id: Some("item_ogre_axe".into()),
                        icon_confidence: 0.96,
                        price: Some(400),
                        base_price: Some(500),
                        price_confidence: 0.95,
                        is_owned: false,
                        has_discount: true,
                        affix_polarity: AffixPolarity::Positive(AffixRarity::Rare),
                        affix_text: Some("攻击速度 +25".into()),
                    },
                    ShopComponentObs {
                        col_idx: 0,
                        row_idx: 1,
                        kind: fulcrum::core::rpg::shop_solver::ComponentCardKind::Plain,
                        card_rect: dummy_rect,
                        item_id: Some("item_boots_of_elves".into()),
                        icon_confidence: 0.94,
                        price: Some(220),
                        base_price: Some(220),
                        price_confidence: 0.94,
                        is_owned: false,
                        has_discount: false,
                        affix_polarity: AffixPolarity::None,
                        affix_text: None,
                    },
                ],
            },
            ShopColumnObs {
                col_idx: 1,
                header_rect: dummy_rect,
                pin_rect: dummy_rect,
                is_pinned: false,
                item_id: Some("item_blade_mail".into()),
                icon_confidence: 0.94,
                total_price: Some(2100),
                price_confidence: 0.94,
                components: vec![ShopComponentObs {
                    col_idx: 1,
                    row_idx: 0,
                    kind: fulcrum::core::rpg::shop_solver::ComponentCardKind::Affixed,
                    card_rect: dummy_rect,
                    item_id: Some("item_blade_mail".into()),
                    icon_confidence: 0.92,
                    price: Some(380),
                    base_price: Some(480),
                    price_confidence: 0.92,
                    is_owned: false,
                    has_discount: true,
                    affix_polarity: AffixPolarity::NegativeCurse,
                    affix_text: Some("最大生命值 -18%".into()),
                }],
            },
        ],
        augment: Some(ShopAugmentObs {
            card_rect: dummy_rect,
            pin_rect: dummy_rect,
            is_pinned: false,
            positive_text: Some("爆栗出击 弹射次数: +2".into()),
            rarity: Some(AffixRarity::Rare),
            curse_text: None,
            price: Some(240),
            price_confidence: 0.95,
        }),
        flash_deals: vec![ShopFlashDealObs {
            deal_idx: 0,
            card_rect: dummy_rect,
            item_id: Some("item_aghanims_shard".into()),
            icon_confidence: 0.98,
            price: Some(320),
            original_price: Some(400),
            price_confidence: 0.98,
            has_discount: true,
        }],
        extra_life: None,
        reroll: Some(ShopRerollObs {
            button_rect: dummy_rect,
            free_rerolls: 1,
            paid_cost: Some(150),
        }),
        visual_gold: Some(1206),
    };
    let shop_res = solve_shop_v2(&db, &tracker, &board, 1206, 150);

    // 2x2 Canvas: each cell 540x660 -> total 1152 x 1392 (<= 1800px)
    let pad = 24i32;
    let gap = 24i32;
    let cell_w = 540i32;
    let cell_h = 660i32;
    let title_h = 28i32;
    let canvas_w = (pad * 2 + cell_w * 2 + gap) as u32; // 1152
    let canvas_h = (pad * 2 + cell_h * 2 + gap) as u32; // 1392
    let mut canvas = RgbaImage::from_pixel(canvas_w, canvas_h, BG_BACKDROP);

    let cells = [
        (pad, pad, "1. 排位 BP · 官方英雄名 + 统一顶栏 + 启动参数提示"),
        (pad + cell_w + gap, pad, "2. 迷乱奇境 · 开局选人态 (暗黑马戏剧场新视觉)"),
        (pad, pad + cell_h + gap, "3. 迷乱奇境 · 局内商店与强化决策 (100% 官方正式文案)"),
        (pad + cell_w + gap, pad + cell_h + gap, "4. 真半透明鼠标穿透实景叠合 (Alt+T · Translucent)"),
    ];
    for &(cx, cy, title) in &cells {
        fill_chamfer(&mut canvas, cx, cy, cell_w, cell_h, 6, Rgba([13, 14, 18, 255]));
        stroke_chamfer(&mut canvas, cx, cy, cell_w, cell_h, 6, Rgba([44, 40, 34, 255]), 1);
        draw_text(&mut canvas, &assets.font, title, 12.5, cx + 10, cy + 4, cell_w - 20, 22, Align::Left, BRASS_GOLD);
    }

    // Panel 1: Mode 1 BP centered in cell 0
    render_v21_panel1_bp(&mut canvas, &assets, cells[0].0 + (cell_w - 460) / 2, cells[0].1 + title_h + 12);

    // Panel 2: Mode 2 HeroPick centered in cell 1
    render_v21_panel2_hero_pick(&mut canvas, &assets, &db, cells[1].0 + (cell_w - 360) / 2, cells[1].1 + title_h + 6);

    // Panel 3: Mode 2 ShopDecision (Standard 96% opaque) centered in cell 2
    let std_alpha = fulcrum::core::model::OpacityPreset::Standard.surface_alphas(false, false);
    render_v21_rpg_shop(&mut canvas, &assets, &db, &tracker, &shop_res, cells[2].0 + (cell_w - 360) / 2, cells[2].1 + title_h + 6, std_alpha, false);

    // Panel 4: Real live-capture dark game background + Translucent click-through Mode 2 HUD composited on top
    let p4x = cells[3].0 + 4;
    let p4y = cells[3].1 + title_h + 2;
    let p4w = (cell_w - 8) as u32;
    let p4h = (cell_h - title_h - 6) as u32;
    let live_path = Path::new("/Users/rin/.rin/work/fulcrum/live-captures/20261226-screen2.png");
    if live_path.is_file() {
        let src = image::open(live_path)
            .map_err(|e| format!("open live capture {}: {e}", live_path.display()))?
            .to_rgba8();
        let (sw, sh) = src.dimensions();
        // Crop right-hand dark gameplay + shop region preserving aspect ratio of (p4w x p4h)
        let crop_h = sh;
        let crop_w = ((crop_h as f64) * (p4w as f64 / p4h as f64)).round() as u32;
        let crop_w = crop_w.min(sw);
        let crop_x = sw.saturating_sub(crop_w);
        let cropped = image::imageops::crop_imm(&src, crop_x, 0, crop_w, crop_h).to_image();
        let resized = image::imageops::resize(&cropped, p4w, p4h, FilterType::Triangle);
        for yy in 0..p4h {
            for xx in 0..p4w {
                let px = *resized.get_pixel(xx, yy);
                canvas.put_pixel(p4x as u32 + xx, p4y as u32 + yy, px);
            }
        }
    } else {
        fill_rect(&mut canvas, p4x, p4y, p4w as i32, p4h as i32, Rgba([22, 18, 28, 255]));
    }
    let trans_alpha = fulcrum::core::model::OpacityPreset::Translucent.surface_alphas(true, false);
    render_v21_rpg_shop(
        &mut canvas,
        &assets,
        &db,
        &tracker,
        &shop_res,
        cells[3].0 + (cell_w - 360) / 2,
        cells[3].1 + title_h + 6,
        trans_alpha,
        true,
    );

    canvas
        .save_with_format(&out_path, ImageFormat::Png)
        .map_err(|e| format!("save {}: {e}", out_path.display()))?;
    println!(
        "Saved Fulcrum v2.1 4-panel verification collage: {} ({}x{})",
        out_path.display(),
        canvas_w,
        canvas_h
    );
    Ok(())
}

#[cfg(test)]
mod trio_capture_tests {
    use super::*;
    use fulcrum::core::rpg::vision_layout::{
        detect_rpg_scene, match_trio_by_title, trio_popup_layout, RpgScreenScene,
    };
    use fulcrum::core::vision::RpgIconMatcher;

    #[test]
    fn lina_trio_live_capture_title_band_and_matching_regression() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let cat_bytes = fs::read(root.join("assets/rpg_catalog.json")).unwrap();
        let db = RpgCatalogDb::from_json(&cat_bytes).unwrap();

        for (title, expected_id) in [
            ("基恩信标", "item_dark_carnival_relic_deploy_turrets"),
            ("最亮核心", "item_dark_carnival_relic_brightest_core"),
            ("巫毒法杖", "item_dark_carnival_relic_death_ward"),
        ] {
            let (kind, id, _) = match_trio_by_title(&db, title)
                .unwrap_or_else(|| panic!("must match souvenir `{title}`"));
            assert_eq!(kind, TrioCardKind::Souvenir);
            assert_eq!(id, expected_id);
        }

        let path =
            Path::new("/Users/rin/.rin/work/fulcrum/live-captures/20261226-souvenir-lina-miss.png");
        if !path.is_file() {
            return;
        }
        let img = image::open(path).unwrap().to_rgb8();
        let (cw, ch) = img.dimensions();
        let rgb = img.as_raw();
        let icon_bytes = fs::read(root.join("assets/rpg_icons.bin")).unwrap();
        let matcher = RpgIconMatcher::from_atlas_and_catalog(&icon_bytes, &db).unwrap();
        assert_eq!(
            detect_rpg_scene(rgb, cw, ch, &matcher),
            RpgScreenScene::TrioPopup
        );

        let layout = trio_popup_layout(cw, ch);
        for (ci, card) in layout.cards.iter().enumerate() {
            let tr = card.title_rect;
            let mut bright = 0usize;
            let mut total = 0usize;
            let mut max_luma = 0u8;
            for y in tr.y..(tr.y + tr.h).min(ch) {
                for x in tr.x..(tr.x + tr.w).min(cw) {
                    let i = ((y as usize) * (cw as usize) + (x as usize)) * 3;
                    let luma = ((rgb[i] as u32 * 299
                        + rgb[i + 1] as u32 * 587
                        + rgb[i + 2] as u32 * 114)
                        / 1000) as u8;
                    if luma > max_luma {
                        max_luma = luma;
                    }
                    if luma >= 150 {
                        bright += 1;
                    }
                    total += 1;
                }
            }
            let frac = bright as f64 / total.max(1) as f64;
            assert!(
                max_luma >= 200 && frac >= 0.015,
                "card {ci} title_rect {:?} missed bright title text (max_luma={max_luma}, frac={frac:.4})",
                tr
            );
        }
    }
}
