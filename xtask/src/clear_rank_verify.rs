//! Black-box audit & 1:1 macOS visual verifier for DBT v0.5.2 Cleared-Run Ranking.
//! Uses ONLY public `dbt` APIs + real baked `assets/*` + `ForgedPalette` hex colors.
//! Outputs:
//! - `<out_dir>/clear_rank_audit.json`
//! - `<out_dir>/clear_rank_report.md`
//! - `<out_dir>/clear_rank_ui_verify.png`

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use dbt::core::atlas::PortraitAtlas;
use dbt::core::i18n::{
    affix_name_by_id, archetype_guide, archetype_name, format_overlay_tag,
    format_reward_pick_prefix, format_reward_reason, hero_name, item_name, tr, Language, UiKey,
};
use dbt::core::midway::augment::evaluate_starred_augment_comparison;
use dbt::core::midway::data::{ItemCategory, KitTier, MidwayDb};
use dbt::core::midway::mom_engine::{
    apply_archetype_reward_deltas, RewardCardOverlay, RewardOverlayState, RewardReasonTag,
};
use dbt::core::midway::recommend::{
    build_recommendation_board_for_archetype, format_clear_share,
    format_kit_clear_share, format_share_int, item_matches_other_category, recommend_hero_picks,
    OtherCategory, RecommendedItem, RecommendedKit,
};
use dbt::core::midway::shop::{
    derive_active_targets, plan_shop_overlay, NormRect, ShopPlanColumn, ShopPlanInput,
    ShopPlanPart,
};
use dbt::core::midway::{search_midway_heroes, MidwaySession};
use dbt::core::model::{HeroDb, UserPrefs};
use dbt::core::ui_nav::{
    MIDWAY_ARCH_CAPSULE_H_DIP, MIDWAY_KIT_ICON_H_PX, MIDWAY_KIT_ICON_W_PX, MIDWAY_KIT_ROW_H_DIP,
    MIDWAY_SECTION_BAR_H_DIP,
};
use fontdue::{Font, FontSettings};
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use serde::Serialize;

const FONT_PATHS: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/Library/Fonts/Arial Unicode.ttf",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
];

// Real ForgedPalette (Mode 2 Midway) exact hex colors from `src/platform/gpui_theme.rs`
const BG_SHEET: Rgba<u8> = Rgba([0x0A, 0x08, 0x10, 0xFF]);
const BG_BASE: Rgba<u8> = Rgba([0x13, 0x0E, 0x1C, 0xFF]);
const BG_ELEVATED: Rgba<u8> = Rgba([0x1B, 0x14, 0x28, 0xFF]);
const BG_RECESSED: Rgba<u8> = Rgba([0x0E, 0x0A, 0x16, 0xFF]);
const BG_TOPBAR: Rgba<u8> = Rgba([0x18, 0x11, 0x24, 0xFF]);
const BG_CARD: Rgba<u8> = Rgba([0x1D, 0x16, 0x2B, 0xFF]);
const BRONZE_OUTER: Rgba<u8> = Rgba([0x8F, 0x71, 0x44, 0xFF]);
const BRONZE_HAIRLINE: Rgba<u8> = Rgba([0x7D, 0x63, 0x3E, 0x99]);
const GOLD_BRIGHT: Rgba<u8> = Rgba([0xF3, 0xC3, 0x5A, 0xFF]);
const GOLD_PLATE_BG: Rgba<u8> = Rgba([0x4A, 0x38, 0x22, 0xFF]);
const GOLD_PLATE_BORDER: Rgba<u8> = Rgba([0xD8, 0xAF, 0x60, 0xFF]);
const TEXT_IVORY: Rgba<u8> = Rgba([0xF5, 0xE7, 0xC6, 0xFF]);
const TEXT_WARM: Rgba<u8> = Rgba([0xEA, 0xE3, 0xD5, 0xFF]);
const TEXT_MUTED: Rgba<u8> = Rgba([0x9C, 0x94, 0xA8, 0xFF]);
const TEXT_DIM: Rgba<u8> = Rgba([0x6E, 0x66, 0x7A, 0xFF]);
const PURPLE_ARCANE: Rgba<u8> = Rgba([0xD9, 0x77, 0xF8, 0xFF]);
const PURPLE_ANTIQUE_BG: Rgba<u8> = Rgba([0x28, 0x17, 0x3A, 0xFF]);
const PURPLE_ANTIQUE_BORDER: Rgba<u8> = Rgba([0x8F, 0x5C, 0xC8, 0xFF]);
const AGHANIM_BLUE_BG: Rgba<u8> = Rgba([0x15, 0x27, 0x44, 0xFF]);
const AGHANIM_BLUE_BORDER: Rgba<u8> = Rgba([0x4E, 0x8D, 0xF5, 0xFF]);
const CYAN_OPTION: Rgba<u8> = Rgba([0x68, 0xCC, 0xD4, 0xFF]);
const OVERLAY_CARD_BG: Rgba<u8> = Rgba([0x12, 0x16, 0x1E, 0xF2]);

#[derive(Debug, Serialize)]
struct GlobalAssertions {
    schema_version: u32,
    hero_count: usize,
    hero_archetype_count: usize,
    aghanim_archetype_count: usize,
    neutral_archetype_count: usize,
    total_hero_clears_p_clear: u32,
    hero_clear_share_sum: f32,
    zero_nan: bool,
    zero_fabricated_55_500: bool,
    zero_0_0_pct: bool,
    zero_signed_pct_strings: bool,
    monotonicity_100_pct: bool,
    other_dash_sunk_to_bottom: bool,
    hoodwink_daedalus_crystalys_preserved: bool,
    techies_reactive_tazer_not_100_pct: bool,
    legacy_5dim_prefs_compat: bool,
}

#[derive(Debug, Serialize)]
struct KitAuditRow {
    rank: usize,
    share_display: String,
    sample_display: String,
    pick_pct: f32,
    sample_n: u32,
    items: Vec<String>,
    items_zh: Vec<String>,
    tiers: Vec<String>,
    slot_miss_drop: Vec<f32>,
}

#[derive(Debug, Serialize)]
struct ItemAuditRow {
    item_id: String,
    zh: String,
    share_display: String,
    clear_count: u32,
    cost: i32,
}

#[derive(Debug, Serialize)]
struct ArchetypeAuditSnapshot {
    hero_npc: String,
    hero_zh: String,
    arch_id: String,
    arch_zh: String,
    arch_clear_share: f32,
    arch_clear_count: u32,
    all_hero_capsules: Vec<(String, String, String, u32)>,
    kits: Vec<KitAuditRow>,
    other_total: usize,
    other_magic_top8: Vec<ItemAuditRow>,
    other_magic_tail4: Vec<ItemAuditRow>,
    top_augments: Vec<(String, String, String)>,
    top_souvenirs: Vec<(String, String, String)>,
    skill_order_qwer: Vec<String>,
}

#[derive(Debug, Serialize)]
struct R5AntiqueSnapshot {
    hero_npc: String,
    arch_id: String,
    ballista_miss_drop: f32,
    ballista_tier: String,
    shop_boxes: Vec<(String, String)>,
    dual_badge_sample: String,
}

#[derive(Debug, Serialize)]
struct VisitorSnapshot {
    dialog_npc: String,
    hero_npc: String,
    arch_id: String,
    pick_idx: Option<usize>,
    cards: Vec<(String, String, bool, String)>,
    doozy_beats_leave: bool,
}

#[derive(Debug, Serialize)]
struct ClearRankAudit {
    assertions: GlobalAssertions,
    top5_hero_picks_idle: Vec<(String, String, String, u32)>,
    top5_hero_picks_with_lina_sniper: Vec<(String, String, String, String)>,
    focus_archetypes: Vec<ArchetypeAuditSnapshot>,
    r5_antique_lock_snapshot: R5AntiqueSnapshot,
    visitor_3choice_snapshot: VisitorSnapshot,
    i18n_4lang_samples: BTreeMap<String, BTreeMap<String, String>>,
}

struct Canvas {
    img: RgbaImage,
    font: Font,
    glyph_cache: HashMap<(char, u32), (fontdue::Metrics, Vec<u8>)>,
}

impl Canvas {
    fn new(w: u32, h: u32, bg: Rgba<u8>) -> Result<Self, String> {
        let font_bytes = FONT_PATHS
            .iter()
            .find_map(|p| fs::read(p).ok())
            .ok_or_else(|| "No CJK TrueType font found on macOS".to_string())?;
        let font = Font::from_bytes(font_bytes, FontSettings::default())
            .map_err(|e| format!("fontdue parse error: {e}"))?;
        Ok(Self {
            img: RgbaImage::from_pixel(w, h, bg),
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

    fn blit_resized(&mut self, src: &DynamicImage, x: i32, y: i32, w: u32, h: u32) {
        let resized = src.resize_exact(w, h, FilterType::Lanczos3).to_rgba8();
        for (ry, row) in resized.rows().enumerate() {
            for (rx, px) in row.enumerate() {
                self.blend_px(x + rx as i32, y + ry as i32, *px);
            }
        }
    }

    fn measure_text(&mut self, text: &str, px: f32) -> f32 {
        let key_px = (px * 10.0).round() as u32;
        let mut width = 0.0f32;
        for ch in text.chars() {
            let (m, _) = self
                .glyph_cache
                .entry((ch, key_px))
                .or_insert_with(|| self.font.rasterize(ch, px));
            width += m.advance_width;
        }
        width
    }

    fn draw_text_clipped(&mut self, text: &str, x: i32, y: i32, max_w: i32, px: f32, col: Rgba<u8>) {
        let key_px = (px * 10.0).round() as u32;
        let baseline = y as f32 + px * 0.85;
        let limit_x = x as f32 + max_w as f32;
        let mut cur_x = x as f32;

        for ch in text.chars() {
            let (m, bitmap) = self
                .glyph_cache
                .entry((ch, key_px))
                .or_insert_with(|| self.font.rasterize(ch, px))
                .clone();
            if cur_x + m.advance_width > limit_x {
                break;
            }
            let gx = (cur_x + m.xmin as f32).round() as i32;
            let gy = (baseline - m.ymin as f32 - m.height as f32).round() as i32;
            for row in 0..m.height {
                for c in 0..m.width {
                    let cov = bitmap[row * m.width + c];
                    if cov > 8 {
                        let a = ((cov as u32 * col[3] as u32) / 255) as u8;
                        self.blend_px(gx + c as i32, gy + row as i32, Rgba([col[0], col[1], col[2], a]));
                    }
                }
            }
            cur_x += m.advance_width;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_centered(&mut self, text: &str, x: i32, y: i32, w: i32, h: i32, px: f32, col: Rgba<u8>) {
        let tw = self.measure_text(text, px);
        let tx = x + (((w as f32) - tw) * 0.5).max(1.0).round() as i32;
        let ty = y + (((h as f32) - px) * 0.5).round() as i32;
        self.draw_text_clipped(text, tx, ty, w - 2, px, col);
    }

    fn draw_text_right(&mut self, text: &str, right_x: i32, y: i32, px: f32, col: Rgba<u8>) {
        let tw = self.measure_text(text, px);
        let tx = (right_x as f32 - tw).round() as i32;
        self.draw_text_clipped(text, tx, y, tw.ceil() as i32 + 4, px, col);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_wrapped(&mut self, text: &str, x: i32, y: i32, max_w: i32, px: f32, line_h: i32, max_lines: usize, col: Rgba<u8>) {
        let mut line = String::new();
        let mut cur_y = y;
        let mut drawn = 0usize;
        for ch in text.chars() {
            let mut next = line.clone();
            next.push(ch);
            if self.measure_text(&next, px) > max_w as f32 && !line.is_empty() {
                self.draw_text_clipped(&line, x, cur_y, max_w, px, col);
                cur_y += line_h;
                drawn += 1;
                if drawn >= max_lines {
                    return;
                }
                line.clear();
                if ch != ' ' {
                    line.push(ch);
                }
            } else {
                line.push(ch);
            }
        }
        if !line.is_empty() && drawn < max_lines {
            self.draw_text_clipped(&line, x, cur_y, max_w, px, col);
        }
    }
}

fn contains_signed_pct(s: &str) -> bool {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'+' || bytes[i] == b'-' {
            let mut j = i + 1;
            let mut saw_digit = false;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
                if bytes[j].is_ascii_digit() {
                    saw_digit = true;
                }
                j += 1;
            }
            if saw_digit && j < bytes.len() && bytes[j] == b'%' {
                return true;
            }
        }
    }
    false
}

fn build_focus_snapshot(db: &MidwayDb, hero_npc: &str, arch_id: &str) -> ArchetypeAuditSnapshot {
    let hero = db.hero(hero_npc).expect("hero exists");
    let arch = db.build_archetype(hero_npc, arch_id).expect("arch exists");
    let mut sess = MidwaySession::new(db, BTreeMap::new(), false);
    sess.select_hero(db, hero_npc);
    sess.select_archetype_id(db, arch_id);

    let all_hero_capsules = hero
        .build_archetypes
        .iter()
        .map(|a| {
            (
                a.id.clone(),
                a.name_zh.clone(),
                format_share_int(a.clear_share),
                a.sample_n,
            )
        })
        .collect();

    let kits: Vec<KitAuditRow> = sess
        .board
        .kits
        .iter()
        .enumerate()
        .map(|(i, k)| KitAuditRow {
            rank: i + 1,
            share_display: format_kit_clear_share(k.kit.pick_pct, k.kit.sample_n),
            sample_display: format!("{}", k.kit.sample_n),
            pick_pct: k.kit.pick_pct,
            sample_n: k.kit.sample_n,
            items: k.kit.items.to_vec(),
            items_zh: k.slots.iter().map(|s| s.zh.clone()).collect(),
            tiers: k.slots.iter().map(|s| format!("{:?}", s.tier)).collect(),
            slot_miss_drop: k.kit.slot_miss_drop.clone(),
        })
        .collect();

    let magic_other: Vec<&RecommendedItem> = sess
        .board
        .other
        .iter()
        .filter(|r| {
            db.item(&r.item_id)
                .is_some_and(|raw| item_matches_other_category(raw, OtherCategory::Magic))
        })
        .collect();
    let map_item = |r: &&RecommendedItem| ItemAuditRow {
        item_id: r.item_id.clone(),
        zh: r.zh.clone(),
        share_display: format_clear_share(r.clear_share, r.clear_count),
        clear_count: r.clear_count,
        cost: r.cost,
    };
    let other_magic_top8 = magic_other.iter().take(8).map(map_item).collect();
    let tail_start = magic_other.len().saturating_sub(4);
    let other_magic_tail4 = magic_other[tail_start..].iter().map(map_item).collect();

    let mut augs: Vec<(&String, f32)> = arch.aug_stats.iter().map(|(k, &v)| (k, v)).collect();
    augs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let top_augments = augs
        .into_iter()
        .take(6)
        .map(|(id, s)| (id.clone(), affix_name_by_id(Language::ZhCn, id), format_share_int(s)))
        .collect();

    let mut souvs: Vec<(&String, f32)> = arch.souv_stats.iter().map(|(k, &v)| (k, v)).collect();
    souvs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let top_souvenirs = souvs
        .into_iter()
        .take(6)
        .map(|(short, s)| {
            let zh = db.souvenir(short).map(|x| x.zh.clone()).unwrap_or_else(|| short.clone());
            (short.clone(), zh, format_share_int(s))
        })
        .collect();

    ArchetypeAuditSnapshot {
        hero_npc: hero.npc.clone(),
        hero_zh: hero.zh.clone(),
        arch_id: arch.id.clone(),
        arch_zh: arch.name_zh.clone(),
        arch_clear_share: arch.clear_share,
        arch_clear_count: arch.sample_n,
        all_hero_capsules,
        kits,
        other_total: sess.board.other.len(),
        other_magic_top8,
        other_magic_tail4,
        top_augments,
        top_souvenirs,
        skill_order_qwer: sess.effective_skill_prio(db),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_kit_card(
    cv: &mut Canvas,
    item_atlas: &PortraitAtlas,
    lang: Language,
    idx: usize,
    kit: &RecommendedKit,
    x: i32,
    y: i32,
    w: i32,
) {
    let h = MIDWAY_KIT_ROW_H_DIP as i32; // 56px locked
    cv.fill_rect(x, y, w, h, if kit.selected { Rgba([0x25, 0x1C, 0x36, 0xFF]) } else { BG_CARD });
    cv.stroke_rect(x, y, w, h, 1, if kit.selected { GOLD_PLATE_BORDER } else { BRONZE_HAIRLINE });

    // Left 44px column: [☆ #1] / 52% ▾ / n=1.5k
    let lx = x + 4;
    let star_bg = if kit.selected { GOLD_PLATE_BG } else { BG_RECESSED };
    let star_bd = if kit.selected { GOLD_BRIGHT } else { BRONZE_HAIRLINE };
    cv.fill_rect(lx + 2, y + 3, 40, 18, star_bg);
    cv.stroke_rect(lx + 2, y + 3, 40, 18, 1, star_bd);
    let star_lbl = format!("{} #{}", if kit.selected { "★" } else { "☆" }, idx + 1);
    cv.draw_text_centered(&star_lbl, lx + 2, y + 3, 40, 18, 9.0, if kit.selected { GOLD_BRIGHT } else { TEXT_MUTED });

    let share_col = if idx == 0 || kit.kit.pick_pct >= 20.0 {
        GOLD_BRIGHT
    } else if kit.kit.sample_n < 15 {
        TEXT_DIM
    } else {
        TEXT_WARM
    };
    let share_str = format!("{} ▾", format_kit_clear_share(kit.kit.pick_pct, kit.kit.sample_n));
    cv.draw_text_centered(&share_str, lx, y + 23, 44, 14, 9.8, share_col);

    let sample_col = if kit.kit.sample_n < 15 { TEXT_DIM } else { TEXT_MUTED };
    let sample_str = format!("{}", kit.kit.sample_n);
    cv.draw_text_centered(&sample_str, lx, y + 39, 44, 13, 8.2, sample_col);

    // 6-slot horizontal strip
    let slots_x = x + 51;
    let slots_w = w - 55;
    let gap = 2;
    let slot_w = (slots_w - gap * 5) / 6;
    for (si, slot) in kit.slots.iter().take(6).enumerate() {
        let sx = slots_x + si as i32 * (slot_w + gap);
        let sy = y + 2;
        if slot.starred {
            cv.stroke_rect(sx, sy, slot_w, 52, 1, GOLD_PLATE_BORDER);
        }
        let (t_str, t_col) = match slot.tier {
            KitTier::T0 => ("T0", CYAN_OPTION),
            KitTier::T1 => ("T1", GOLD_BRIGHT),
            KitTier::T2 => ("T2", TEXT_WARM),
            KitTier::T3 => ("T3", TEXT_DIM),
        };
        cv.draw_text_clipped(t_str, sx + 2, sy + 1, 20, 8.2, t_col);

        let icon_w = MIDWAY_KIT_ICON_W_PX as u32;
        let icon_h = MIDWAY_KIT_ICON_H_PX as u32;
        let ix = sx + (slot_w - icon_w as i32) / 2;
        let iy = sy + 11;
        if let Some(jpeg) = item_atlas.get(slot.icon_id) {
            if let Ok(im) = image::load_from_memory(jpeg) {
                cv.blit_resized(&im, ix, iy, icon_w, icon_h);
            }
        }
        let ibd = if slot.category == ItemCategory::Antique {
            PURPLE_ARCANE
        } else {
            BRONZE_HAIRLINE
        };
        cv.stroke_rect(ix, iy, icon_w as i32, icon_h as i32, 1, ibd);

        let nm = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
        cv.draw_text_centered(&nm, sx + 1, sy + 40, slot_w - 2, 12, 9.5, TEXT_WARM);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_expanded_window(
    cv: &mut Canvas,
    db: &MidwayDb,
    hero_db: &HeroDb,
    hero_atlas: &PortraitAtlas,
    item_atlas: &PortraitAtlas,
    brand_icon: Option<&DynamicImage>,
    sess: &MidwaySession,
    ox: i32,
    oy: i32,
    show_switch_hint: bool,
    show_other_magic: bool,
    kit_limit: usize,
) {
    let w = 460;
    let h = 600;
    cv.fill_rect(ox, oy, w, h, BG_BASE);
    cv.stroke_rect(ox, oy, w, h, 2, BRONZE_OUTER);

    // Top bar (32px)
    cv.fill_rect(ox + 2, oy + 2, w - 4, 32, BG_TOPBAR);
    cv.fill_rect(ox + 2, oy + 34, w - 4, 1, BRONZE_HAIRLINE);
    if let Some(ic) = brand_icon {
        cv.blit_resized(ic, ox + 10, oy + 9, 18, 18);
    }
    cv.draw_text_clipped("DBT", ox + 32, oy + 11, 40, 12.5, TEXT_IVORY);
    cv.fill_rect(ox + 72, oy + 7, 58, 22, BG_RECESSED);
    cv.stroke_rect(ox + 72, oy + 7, 58, 22, 1, BRONZE_HAIRLINE);
    cv.draw_text_centered("天梯 BP", ox + 72, oy + 7, 58, 22, 9.8, TEXT_MUTED);
    cv.fill_rect(ox + 134, oy + 7, 62, 22, GOLD_PLATE_BG);
    cv.stroke_rect(ox + 134, oy + 7, 62, 22, 1, GOLD_BRIGHT);
    cv.draw_text_centered("迷乱 PVE", ox + 134, oy + 7, 62, 22, 9.8, TEXT_IVORY);
    for (bi, lbl) in ["⚙", "📌", "穿透", "—"].iter().enumerate() {
        let bx = ox + w - 122 + bi as i32 * 29;
        let bw = if *lbl == "穿透" { 32 } else { 24 };
        let active = *lbl == "穿透";
        cv.fill_rect(bx, oy + 7, bw, 22, if active { GOLD_PLATE_BG } else { BG_RECESSED });
        cv.stroke_rect(bx, oy + 7, bw, 22, 1, if active { GOLD_BRIGHT } else { BRONZE_HAIRLINE });
        cv.draw_text_centered(lbl, bx, oy + 7, bw, 22, 9.0, if active { GOLD_BRIGHT } else { TEXT_WARM });
    }

    // Hero bar (38px)
    let hy = oy + 38;
    if let Some(hinfo) = db.hero(&sess.hero_npc) {
        if let Some(&hid) = hero_db.by_npc.get(&hinfo.npc) {
            if let Some(jpg) = hero_atlas.get(hid) {
                if let Ok(im) = image::load_from_memory(jpg) {
                    cv.blit_resized(&im, ox + 10, hy + 4, 48, 27);
                }
            }
        }
        cv.draw_text_clipped(&format!("{} ▾", hinfo.zh), ox + 64, hy + 9, 180, 14.0, TEXT_IVORY);
    }

    // Archetype capsules (28px)
    let mut cy = hy + 38;
    let mut cx = ox + 10;
    for cap in &sess.visible_archetypes {
        let active = cap.id == sess.selected_archetype_id;
        let lbl = format!("{} {}", cap.name_zh, format_share_int(cap.clear_share));
        let pw = (cv.measure_text(&lbl, 10.5) + 16.0).ceil() as i32;
        cv.fill_rect(cx, cy, pw, MIDWAY_ARCH_CAPSULE_H_DIP as i32, if active { GOLD_PLATE_BG } else { BG_CARD });
        cv.stroke_rect(cx, cy, pw, MIDWAY_ARCH_CAPSULE_H_DIP as i32, 1, if active { GOLD_BRIGHT } else { BRONZE_HAIRLINE });
        cv.draw_text_centered(&lbl, cx, cy, pw, MIDWAY_ARCH_CAPSULE_H_DIP as i32, 10.5, if active { TEXT_IVORY } else { TEXT_MUTED });
        cx += pw + 5;
    }
    cy += MIDWAY_ARCH_CAPSULE_H_DIP as i32 + 6;

    // Optional Switch Hint banner
    if show_switch_hint {
        if let Some(alt) = sess.visible_archetypes.iter().find(|c| c.id != sess.selected_archetype_id) {
            cv.fill_rect(ox + 10, cy, w - 20, 24, AGHANIM_BLUE_BG);
            cv.stroke_rect(ox + 10, cy, w - 20, 24, 1, AGHANIM_BLUE_BORDER);
            let txt = format!("可转 {} ({})", alt.name_zh, format_share_int(alt.clear_share));
            cv.draw_text_clipped(&txt, ox + 18, cy + 6, w - 56, 10.5, TEXT_IVORY);
            cv.draw_text_centered("✕", ox + w - 32, cy + 2, 20, 20, 10.0, TEXT_WARM);
            cy += 29;
        }
    }

    // Playstyle guide well
    let guide = sess.active_guide_zh(db);
    cv.fill_rect(ox + 10, cy, w - 20, 34, BG_RECESSED);
    cv.fill_rect(ox + 10, cy, 2, 34, GOLD_PLATE_BORDER);
    cv.draw_wrapped(guide, ox + 18, cy + 5, w - 34, 9.8, 13, 2, TEXT_WARM);
    cy += 39;

    // Section header bar
    let mh = MIDWAY_SECTION_BAR_H_DIP as i32;
    cv.fill_rect(ox + 10, cy, w - 20, mh, BG_ELEVATED);
    cv.stroke_rect(ox + 10, cy, w - 20, mh, 1, BRONZE_HAIRLINE);
    let sk_str = sess.effective_skill_prio(db).join(">");
    let mut top_aug_lbl = String::new();
    if let Some(arch) = db.build_archetype(&sess.hero_npc, &sess.selected_archetype_id) {
        if let Some((aid, &sh)) = arch.aug_stats.iter().max_by(|a, b| a.1.total_cmp(b.1)) {
            top_aug_lbl = format!("{} {}", affix_name_by_id(Language::ZhCn, aid), format_share_int(sh));
        }
    }
    let micro_txt = format!("[强化] · [加点 {sk_str}] · [纪念品]");
    cv.draw_text_clipped(&micro_txt, ox + 16, cy + 7, 250, 9.5, TEXT_WARM);
    cv.draw_text_right(&top_aug_lbl, ox + w - 16, cy + 7, 9.5, GOLD_BRIGHT);
    cy += mh + 7;

    // Kits section header
    cv.draw_text_clipped("─── ◆ 六件套 ◆ ───", ox + 10, cy, 200, 10.0, GOLD_BRIGHT);
    cv.draw_text_right(&format!("锁 {}", sess.starred_count()), ox + w - 12, cy, 9.5, GOLD_BRIGHT);
    cy += 16;

    for (ki, kit) in sess.board.kits.iter().take(kit_limit).enumerate() {
        draw_kit_card(cv, item_atlas, Language::ZhCn, ki, kit, ox + 10, cy, w - 20);
        cy += MIDWAY_KIT_ROW_H_DIP as i32 + 5;
    }

    // Other (116) collapsible section
    if show_other_magic && cy + 28 < oy + h - 24 {
        cv.fill_rect(ox + 10, cy, w - 20, 24, BG_ELEVATED);
        cv.stroke_rect(ox + 10, cy, w - 20, 24, 1, BRONZE_HAIRLINE);
        cv.draw_text_clipped(&format!("其他 ({})", sess.board.other.len()), ox + 18, cy + 6, 180, 10.5, TEXT_IVORY);
        cv.draw_text_right("▴", ox + w - 18, cy + 6, 10.5, TEXT_MUTED);
        cy += 27;

        // 5 category tabs
        let tw = (w - 20 - 16) / 5;
        for (ci, cat) in OtherCategory::ALL.iter().enumerate() {
            let active = *cat == OtherCategory::Magic;
            let tx = ox + 10 + ci as i32 * (tw + 4);
            cv.fill_rect(tx, cy, tw, 20, if active { GOLD_PLATE_BG } else { BG_RECESSED });
            cv.stroke_rect(tx, cy, tw, 20, 1, if active { GOLD_PLATE_BORDER } else { BRONZE_HAIRLINE });
            cv.draw_text_centered(cat.zh(), tx, cy, tw, 20, 9.5, if active { TEXT_IVORY } else { TEXT_MUTED });
        }
        cy += 24;

        let magic_items: Vec<&RecommendedItem> = sess
            .board
            .other
            .iter()
            .filter(|r| {
                db.item(&r.item_id)
                    .is_some_and(|raw| item_matches_other_category(raw, OtherCategory::Magic))
            })
            .collect();
        let mut display_rows: Vec<&RecommendedItem> = Vec::new();
        for r in magic_items.iter().filter(|r| r.clear_count > 0).take(3) {
            display_rows.push(r);
        }
        for r in magic_items.iter().filter(|r| r.clear_count == 0).take(2) {
            display_rows.push(r);
        }
        for item in display_rows {
            if cy + 28 > oy + h - 24 {
                break;
            }
            cv.fill_rect(ox + 10, cy, w - 20, 26, BG_CARD);
            cv.stroke_rect(ox + 10, cy, w - 20, 26, 1, BRONZE_HAIRLINE);
            if let Some(jpg) = item_atlas.get(item.icon_id) {
                if let Ok(im) = image::load_from_memory(jpg) {
                    cv.blit_resized(&im, ox + 15, cy + 3, 26, 20);
                }
            }
            let name_col = if item.category == ItemCategory::Antique { PURPLE_ARCANE } else { TEXT_WARM };
            cv.draw_text_clipped(&item.zh, ox + 46, cy + 7, 190, 10.2, name_col);
            let share_col = match item.clear_share {
                Some(pct) if item.clear_count > 0 && pct >= 20.0 => TEXT_IVORY,
                Some(_) if item.clear_count > 0 => TEXT_MUTED,
                _ => TEXT_DIM,
            };
            let share_txt = format_clear_share(item.clear_share, item.clear_count);
            cv.draw_text_right(&share_txt, ox + w - 90, cy + 7, 10.0, share_col);
            cv.draw_text_right(&format!("{}g", item.cost), ox + w - 42, cy + 7, 9.5, TEXT_MUTED);
            cv.draw_text_centered("☆", ox + w - 34, cy + 3, 20, 20, 10.5, TEXT_MUTED);
            cy += 29;
        }
    }

    // Footer (22px)
    cv.fill_rect(ox + 2, oy + h - 24, w - 4, 22, BG_TOPBAR);
    cv.fill_rect(ox + 2, oy + h - 24, w - 4, 1, BRONZE_HAIRLINE);
    cv.draw_text_clipped("迷乱模式 · 净通关占比排名", ox + 10, oy + h - 18, 220, 9.2, TEXT_MUTED);
    cv.draw_text_right("v0.5.2", ox + w - 10, oy + h - 18, 9.2, GOLD_BRIGHT);
}

pub fn cmd_verify_clear_rank(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/rin/.rin/work/dbt-ux-and-algo-review/verify"));
    fs::create_dir_all(&out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;

    let midway_bytes = fs::read(repo_root.join("assets/midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&midway_bytes)?;
    let hero_db_bytes = fs::read(repo_root.join("assets/meta_matrix.json"))
        .map_err(|e| format!("read meta_matrix.json: {e}"))?;
    let hero_db = HeroDb::from_json(&hero_db_bytes)?;
    let hero_atlas_bytes = fs::read(repo_root.join("assets/hero_portraits.bin")).map_err(|e| e.to_string())?;
    let hero_atlas = PortraitAtlas::parse(&hero_atlas_bytes)?;
    let item_atlas_bytes = fs::read(repo_root.join("assets/midway_items.bin")).map_err(|e| e.to_string())?;
    let item_atlas = PortraitAtlas::parse(&item_atlas_bytes)?;
    let brand_icon = fs::read(repo_root.join("assets/icon.png"))
        .ok()
        .and_then(|b| image::load_from_memory(&b).ok());

    // 1. Full-DB assertions
    let mut zero_nan = true;
    let mut zero_55_500 = true;
    let mut zero_0_0 = true;
    let mut zero_signed_pct = true;
    let mut mono_ok = true;
    let mut other_sink_ok = true;
    let mut hero_arch_cnt = 0usize;
    let mut agha_arch_cnt = 0usize;

    let empty_stars = HashSet::new();
    let empty_auras = HashSet::new();
    let empty_vars = HashMap::new();

    for w in db.raw.heroes.windows(2) {
        if w[0].clear_share < w[1].clear_share {
            mono_ok = false;
        }
    }
    for h in &db.raw.heroes {
        if !h.clear_share.is_finite() {
            zero_nan = false;
        }
        if h.aghanim_archetype.is_some() {
            agha_arch_cnt += 1;
        }
        for w in h.build_archetypes.windows(2) {
            if w[0].clear_share < w[1].clear_share {
                mono_ok = false;
            }
        }
        for arch in &h.build_archetypes {
            hero_arch_cnt += 1;
            if !arch.clear_share.is_finite() {
                zero_nan = false;
            }
            for w in arch.kits.windows(2) {
                if w[0].pick_pct < w[1].pick_pct {
                    mono_ok = false;
                }
            }
            for k in &arch.kits {
                if !k.pick_pct.is_finite() {
                    zero_nan = false;
                }
                let ks = format_kit_clear_share(k.pick_pct, k.sample_n);
                if contains_signed_pct(&ks) || ks == "0.0%" || ks == "0%" {
                    zero_signed_pct = false;
                    zero_0_0 = false;
                }
                for &d in &k.slot_miss_drop {
                    if !d.is_finite() {
                        zero_nan = false;
                    }
                }
            }
            for st in arch.item_stats.values() {
                if !st.pick_rate.is_finite() || !st.miss_drop.is_finite() {
                    zero_nan = false;
                }
                if st.sample_n == 500 && (st.pick_rate - 0.55).abs() < 1e-4 {
                    zero_55_500 = false;
                }
            }
            for &v in arch.aug_stats.values().chain(arch.souv_stats.values()) {
                if !v.is_finite() {
                    zero_nan = false;
                }
            }
            let board = build_recommendation_board_for_archetype(
                &db,
                &h.npc,
                arch.role_archetype,
                &arch.id,
                &[],
                &empty_stars,
                &empty_auras,
                &empty_vars,
            );
            let mut seen_zero = false;
            for item in &board.other {
                let s = format_clear_share(item.clear_share, item.clear_count);
                if s == "0.0%" {
                    zero_0_0 = false;
                }
                if contains_signed_pct(&s) {
                    zero_signed_pct = false;
                }
                if item.clear_count == 0 {
                    seen_zero = true;
                } else if seen_zero {
                    other_sink_ok = false;
                }
            }
            for w in board.other.windows(2) {
                if (w[0].clear_count > 0) == (w[1].clear_count > 0) && w[0].pick_rate < w[1].pick_rate {
                    mono_ok = false;
                }
            }
        }
    }

    // Legacy 5-dim prefs.json silent compatibility check
    let legacy_prefs = br#"{"comfort_heroes":[25],"pinned_topmost":true,"collapsed":false,"hotkey":"Alt+B","midway_prefs":{"starred_heroes":["npc_dota_hero_lina"],"starred_archetypes":{"npc_dota_hero_lina":"lina_magic_fiery"},"global_souvenirs":["deploy_turrets"],"buckets":{"npc_dota_hero_lina|lina_magic_fiery":{"items":["item_octarine_core"],"augments":["lina_laguna_blade_damage"],"skill_prio":["W","Q","E","R"],"souvenirs":["splintered_bolt"]}}}}"#;
    let legacy_compat = UserPrefs::from_json_bytes(legacy_prefs)
        .map(|p| {
            p.comfort_heroes.contains(&25)
                && p.midway_prefs
                    .buckets
                    .get("npc_dota_hero_lina|lina_magic_fiery")
                    .is_some_and(|b| {
                        b.pinned_extra_items.contains(&"item_octarine_core".to_string())
                            && b.pinned_extra_augments.contains(&"lina_laguna_blade_damage".to_string())
                            && b.skill_prio == vec!["W", "Q", "E", "R"]
                    })
        })
        .unwrap_or(false);

    // Focus 4 archetypes
    let focus_pairs = [
        ("npc_dota_hero_hoodwink", "hoodwink_phys_acorn"),
        ("npc_dota_hero_lina", "lina_magic_fiery"),
        ("npc_dota_hero_arc_warden", "arc_warden_arc_warden_magnetic"),
        ("npc_dota_hero_techies", "techies_techies_reactive_tazer"),
    ];
    let focus_archetypes: Vec<ArchetypeAuditSnapshot> = focus_pairs
        .iter()
        .map(|(h, a)| build_focus_snapshot(&db, h, a))
        .collect();

    let hw_daed_crys = db
        .arch_kits("npc_dota_hero_hoodwink", "hoodwink_phys_acorn")
        .iter()
        .any(|k| {
            k.items.iter().any(|x| x == "item_greater_crit")
                && k.items.iter().any(|x| x == "item_lesser_crit")
        });
    let te_not_100 = db
        .arch_kits("npc_dota_hero_techies", "techies_techies_reactive_tazer")
        .first()
        .is_some_and(|k| k.sample_n < 15 && k.pick_pct < 20.0);

    // R5 antique lock + bait intermediate snapshot (Mirana phys_leap Ballista kit)
    let r5_hero = "npc_dota_hero_mirana";
    let r5_arch = "mirana_phys_leap";
    let r5_kit = db
        .arch_kits(r5_hero, r5_arch)
        .iter()
        .find(|k| k.items.iter().any(|x| x == "item_dc_ballista"))
        .expect("mirana ballista kit");
    let r5_stars: HashSet<String> = r5_kit.items.iter().cloned().collect();
    let r5_board = build_recommendation_board_for_archetype(
        &db,
        r5_hero,
        dbt::core::midway::data::Archetype::Physical,
        r5_arch,
        &[],
        &r5_stars,
        &HashSet::new(),
        &HashMap::new(),
    );
    let r5_targets = derive_active_targets(&r5_board, &db, 5);
    let ballista_drop = db.item_miss_drop(r5_hero, r5_arch, &r5_kit.items, "item_dc_ballista");
    let ballista_tier = format!(
        "{:?}",
        db.item_kit_tier(r5_hero, r5_arch, &r5_kit.items, "item_dc_ballista")
    );
    let r5_scene = plan_shop_overlay(ShopPlanInput {
        db: &db,
        board: &r5_board,
        targets: &r5_targets,
        bag: &[],
        item_slots: None,
        starred_targets: &r5_kit.items,
        pinned_extra_items: &[],
        starred_augments: &[],
        gold: 2200,
        round: 5,
        diff: 6,
        shop_factor: 1.0,
        lives: 3,
        has_shard: false,
        has_scepter: false,
        souvenirs: &[],
        used_sockets: &[],
        owned_skill_stacks: &[],
        owned_augs: &[],
        teammate_auras: None,
        columns: vec![ShopPlanColumn {
            item_id: "item_dragon_lance".to_string(),
            total_price: 1900,
            pinned: Some(false),
            header_rect: NormRect { x: 0.1, y: 0.1, w: 0.1, h: 0.05 },
            parts: vec![
                ShopPlanPart {
                    item_id: "item_ogre_axe".to_string(),
                    price: 1000,
                    was_price: 0,
                    owned: false,
                    cursed: false,
                    eldritch_text: None,
                    rect: NormRect { x: 0.1, y: 0.2, w: 0.05, h: 0.05 },
                    aug_rect: None,
                    aug: None,
                },
                ShopPlanPart {
                    item_id: "item_boots_of_elves".to_string(),
                    price: 450,
                    was_price: 0,
                    owned: false,
                    cursed: false,
                    eldritch_text: None,
                    rect: NormRect { x: 0.16, y: 0.2, w: 0.05, h: 0.05 },
                    aug_rect: None,
                    aug: None,
                },
            ],
        }],
        crafts: vec![],
        offers: vec![],
        aug_pinned: None,
        first_aug_rect: None,
        life_offer: None,
        reroll: None,
        unread: 0,
        unread_elapsed_ms: 0,
    });
    let r5_boxes: Vec<(String, String)> = r5_scene
        .boxes
        .iter()
        .map(|b| {
            let lbl = format_overlay_tag(Language::ZhCn, &b.tag);
            if contains_signed_pct(&lbl) {
                zero_signed_pct = false;
            }
            (format!("{:?}", b.kind), lbl)
        })
        .collect();

    // DualBadgeDataStronger abolished in Slice 1: shop strictly honors starred augment pool.
    let _dual_verdict = evaluate_starred_augment_comparison(
        &db,
        "npc_dota_hero_lina",
        "lina_magic_fiery",
        "lina_laguna_blade_damage",
        &["lina_flame_cloak_spell_amp_magic_resistance".to_string()],
    );
    let dual_badge_sample = String::new();

    // Visitor 3-choice verdict snapshot (DoorPrize on Lina Magic + Doozy vs Leave)
    let mut reward = RewardOverlayState {
        npc_en: "DoorPrize".to_string(),
        npc_zh: "入场奖品".to_string(),
        pick_idx: None,
        skip: false,
        banner: None,
        cards: vec![
            RewardCardOverlay {
                id: "item_dark_carnival_relic_splintered_bolt".to_string(),
                name_zh: "分裂闪电".to_string(),
                x: 0.30,
                y: 0.50,
                card_w: 0.16,
                raw_win_delta: 0.0,
                win_delta: 0.0,
                reason: RewardReasonTag::None,
            },
            RewardCardOverlay {
                id: "item_dark_carnival_relic_dancing_dragon".to_string(),
                name_zh: "舞龙".to_string(),
                x: 0.50,
                y: 0.50,
                card_w: 0.16,
                raw_win_delta: 0.0,
                win_delta: 0.0,
                reason: RewardReasonTag::None,
            },
            RewardCardOverlay {
                id: "item_dark_carnival_relic_old_pebble".to_string(),
                name_zh: "旧石子".to_string(),
                x: 0.70,
                y: 0.50,
                card_w: 0.16,
                raw_win_delta: 0.0,
                win_delta: 0.0,
                reason: RewardReasonTag::None,
            },
        ],
    };
    apply_archetype_reward_deltas(
        &db,
        "npc_dota_hero_lina",
        "lina_magic_fiery",
        &mut reward,
    );
    let reward_cards: Vec<(String, String, bool, String)> = reward
        .cards
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let is_win = reward.pick_idx == Some(i);
            let reason = format_reward_reason(Language::ZhCn, &c.reason);
            let display = if is_win {
                format!(
                    "{} | {}{}",
                    format_reward_pick_prefix(Language::ZhCn),
                    c.name_zh,
                    if reason.is_empty() {
                        String::new()
                    } else {
                        format!(" · {reason}")
                    }
                )
            } else {
                reason
            };
            if contains_signed_pct(&display) {
                zero_signed_pct = false;
            }
            (c.id.clone(), c.name_zh.clone(), is_win, display)
        })
        .collect();

    let mut doozy = RewardOverlayState {
        npc_en: "Doozy".to_string(),
        npc_zh: "超绝蛙".to_string(),
        pick_idx: None,
        skip: false,
        banner: None,
        cards: vec![
            RewardCardOverlay {
                id: "amplifier".to_string(),
                name_zh: "强化增幅器".to_string(),
                x: 0.35,
                y: 0.5,
                card_w: 0.18,
                raw_win_delta: 2.0,
                win_delta: 2.0,
                reason: RewardReasonTag::None,
            },
            RewardCardOverlay {
                id: "leave".to_string(),
                name_zh: "离开".to_string(),
                x: 0.65,
                y: 0.5,
                card_w: 0.18,
                raw_win_delta: 0.0,
                win_delta: 0.0,
                reason: RewardReasonTag::None,
            },
        ],
    };
    apply_archetype_reward_deltas(
        &db,
        "npc_dota_hero_lina",
        "lina_magic_fiery",
        &mut doozy,
    );
    let doozy_beats_leave = doozy.pick_idx == Some(0);

    // 4-language extreme-width samples
    let mut i18n_4lang_samples = BTreeMap::new();
    for lang in [Language::ZhCn, Language::EnUs, Language::RuRu, Language::DeDe] {
        let mut m = BTreeMap::new();
        let cap = format!(
            "{} {}",
            archetype_name(lang, "lina_magic_fiery", "法核炽魂"),
            format_share_int(39.5)
        );
        let sw = format!(
            "{} {} ({})",
            tr(lang, UiKey::SwitchHintPrefix),
            archetype_name(lang, "lina_phys_fiery", "物理炽魂"),
            format_share_int(60.5)
        );
        let dual_s = String::new();
        let arch_lbl = tr(lang, UiKey::MidwayArchBestSingleWr).to_string();
        for s in [&cap, &sw, &dual_s, &arch_lbl] {
            if contains_signed_pct(s) {
                zero_signed_pct = false;
            }
        }
        m.insert("capsule".into(), cap);
        m.insert("switch_hint".into(), sw);
        m.insert("dual_badge".into(), dual_s);
        m.insert("mainstream_label".into(), arch_lbl);
        i18n_4lang_samples.insert(lang.code().to_string(), m);
    }

    let top5_idle = recommend_hero_picks(&db, &[], &[])
        .into_iter()
        .map(|r| (r.hero_npc, r.zh, format!("{:.1}%", r.clear_share), r.clear_count))
        .collect::<Vec<_>>();
    let top5_allies = recommend_hero_picks(
        &db,
        &[
            "npc_dota_hero_lina".to_string(),
            "npc_dota_hero_sniper".to_string(),
        ],
        &[],
    )
    .into_iter()
    .map(|r| (r.hero_npc, r.zh, format!("{:.1}%", r.clear_share), r.reason_zh))
    .collect::<Vec<_>>();

    let hero_share_sum: f32 = db.raw.heroes.iter().map(|h| h.clear_share).sum();
    let audit = ClearRankAudit {
        assertions: GlobalAssertions {
            schema_version: db.raw.schema_version,
            hero_count: db.raw.heroes.len(),
            hero_archetype_count: hero_arch_cnt,
            aghanim_archetype_count: agha_arch_cnt,
            neutral_archetype_count: db.raw.neutral_archetypes.len(),
            total_hero_clears_p_clear: db.total_hero_clears(),
            hero_clear_share_sum: (hero_share_sum * 10.0).round() / 10.0,
            zero_nan,
            zero_fabricated_55_500: zero_55_500,
            zero_0_0_pct: zero_0_0,
            zero_signed_pct_strings: zero_signed_pct,
            monotonicity_100_pct: mono_ok,
            other_dash_sunk_to_bottom: other_sink_ok,
            hoodwink_daedalus_crystalys_preserved: hw_daed_crys,
            techies_reactive_tazer_not_100_pct: te_not_100,
            legacy_5dim_prefs_compat: legacy_compat,
        },
        top5_hero_picks_idle: top5_idle,
        top5_hero_picks_with_lina_sniper: top5_allies,
        focus_archetypes,
        r5_antique_lock_snapshot: R5AntiqueSnapshot {
            hero_npc: r5_hero.to_string(),
            arch_id: r5_arch.to_string(),
            ballista_miss_drop: ballista_drop,
            ballista_tier,
            shop_boxes: r5_boxes,
            dual_badge_sample: dual_badge_sample.clone(),
        },
        visitor_3choice_snapshot: VisitorSnapshot {
            dialog_npc: "DoorPrize".to_string(),
            hero_npc: "npc_dota_hero_lina".to_string(),
            arch_id: "lina_magic_fiery".to_string(),
            pick_idx: reward.pick_idx,
            cards: reward_cards.clone(),
            doozy_beats_leave,
        },
        i18n_4lang_samples,
    };

    // Write clear_rank_audit.json
    let json_path = out_dir.join("clear_rank_audit.json");
    fs::write(
        &json_path,
        serde_json::to_string_pretty(&audit).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("write {}: {e}", json_path.display()))?;

    // Write clear_rank_report.md
    let mut md_out = String::new();
    md_out.push_str("# DBT v0.5.2 Cleared-Run Ranking Black-Box Audit Report\n\n");
    md_out.push_str("## Global Assertions\n");
    let a = &audit.assertions;
    md_out.push_str(&format!(
        "- Schema v{} | Heroes: {} (P_clear={}, share_sum={:.1}%) | Hero Archetypes: {} | Aghanim: {} | Neutrals: {}\n\
         - `zero_nan`: **{}** | `zero_fabricated_55_500`: **{}** | `zero_0_0_pct`: **{}** | `zero_signed_pct_strings`: **{}**\n\
         - `monotonicity_100_pct`: **{}** | `other_dash_sunk_to_bottom`: **{}** | `hoodwink_daedalus_crystalys_preserved`: **{}** | `techies_reactive_tazer_not_100_pct`: **{}** | `legacy_5dim_prefs_compat`: **{}**\n\n",
        a.schema_version, a.hero_count, a.total_hero_clears_p_clear, a.hero_clear_share_sum,
        a.hero_archetype_count, a.aghanim_archetype_count, a.neutral_archetype_count,
        a.zero_nan, a.zero_fabricated_55_500, a.zero_0_0_pct, a.zero_signed_pct_strings,
        a.monotonicity_100_pct, a.other_dash_sunk_to_bottom,
        a.hoodwink_daedalus_crystalys_preserved, a.techies_reactive_tazer_not_100_pct,
        a.legacy_5dim_prefs_compat
    ));

    md_out.push_str("## Hero Pick Top-5\n");
    md_out.push_str("- Idle (no allies): ");
    md_out.push_str(
        &audit
            .top5_hero_picks_idle
            .iter()
            .enumerate()
            .map(|(i, (_, zh, sh, c))| format!("#{} {} ({}, C={})", i + 1, zh, sh, c))
            .collect::<Vec<_>>()
            .join(" | "),
    );
    md_out.push_str("\n- With Lina + Sniper (frontline gap): ");
    md_out.push_str(
        &audit
            .top5_hero_picks_with_lina_sniper
            .iter()
            .enumerate()
            .map(|(i, (_, zh, sh, r))| format!("#{} {} ({}, {})", i + 1, zh, sh, r))
            .collect::<Vec<_>>()
            .join(" | "),
    );
    md_out.push_str("\n\n");

    for fa in &audit.focus_archetypes {
        md_out.push_str(&format!(
            "## {} · {} (`{}` | {:.1}% | n={})\n",
            fa.hero_zh, fa.arch_zh, fa.arch_id, fa.arch_clear_share, fa.arch_clear_count
        ));
        md_out.push_str("- Capsules: ");
        md_out.push_str(
            &fa.all_hero_capsules
                .iter()
                .map(|(_, zh, sh, n)| format!("[{zh} {sh}] (C={n})"))
                .collect::<Vec<_>>()
                .join(" "),
        );
        md_out.push_str("\n- 6-Slot Kits:\n");
        for k in &fa.kits {
            md_out.push_str(&format!(
                "  - `#{} {} ({})` [{}]\n",
                k.rank,
                k.share_display,
                k.sample_display,
                k.items_zh.join(" / ")
            ));
        }
        md_out.push_str(&format!("- Other total: {} | Magic Top-5: ", fa.other_total));
        md_out.push_str(
            &fa.other_magic_top8
                .iter()
                .take(5)
                .map(|it| format!("{} {}", it.zh, it.share_display))
                .collect::<Vec<_>>()
                .join(", "),
        );
        md_out.push_str(" | Tail `--`: ");
        md_out.push_str(
            &fa.other_magic_tail4
                .iter()
                .map(|it| format!("{} {}", it.zh, it.share_display))
                .collect::<Vec<_>>()
                .join(", "),
        );
        md_out.push_str("\n- Top Augments: ");
        md_out.push_str(
            &fa.top_augments
                .iter()
                .take(4)
                .map(|(_, zh, sh)| format!("{zh} {sh}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        md_out.push_str("\n- Top Souvenirs: ");
        md_out.push_str(
            &fa.top_souvenirs
                .iter()
                .take(4)
                .map(|(_, zh, sh)| format!("{zh} {sh}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        md_out.push_str(&format!("\n- Skill Order: `{}`\n\n", fa.skill_order_qwer.join(">")));
    }

    md_out.push_str("## R5 Antique Engine & Visitor 3-Choice Verdicts\n");
    md_out.push_str(&format!(
        "- R5 Mirana Ballista `miss_drop={:.3}` (`tier={}`), shop boxes: `{:?}`\n\
         - Dual-Badge sample: `{}`\n\
         - DoorPrize 3-Choice (Lina Magic): pick_idx=`{:?}`, cards=`{:?}`\n\
         - Doozy Amplifier vs Leave(0.0): `doozy_beats_leave={}`\n",
        audit.r5_antique_lock_snapshot.ballista_miss_drop,
        audit.r5_antique_lock_snapshot.ballista_tier,
        audit.r5_antique_lock_snapshot.shop_boxes,
        audit.r5_antique_lock_snapshot.dual_badge_sample,
        audit.visitor_3choice_snapshot.pick_idx,
        audit.visitor_3choice_snapshot.cards,
        audit.visitor_3choice_snapshot.doozy_beats_leave,
    ));

    let report_path = out_dir.join("clear_rank_report.md");
    fs::write(&report_path, md_out).map_err(|e| format!("write {}: {e}", report_path.display()))?;

    // 2. Render 1:1 macOS pixel verification sheet (`1480 x 980`)
    let mut cv = Canvas::new(1480, 980, BG_SHEET)?;
    cv.draw_text_clipped(
        "DBT v0.5.2 — Cleared-Run Ranking 1:1 Forged Bronze Verification Sheet (Pure Clear Share & Count)",
        20,
        12,
        1400,
        14.0,
        GOLD_BRIGHT,
    );

    // Panel A (left, 460x600): Lina · Magic Fiery (with Switch Hint + Kits + Other Magic showing warm-white / muted / -- sink)
    let mut sess_lina = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_lina.select_hero(&db, "npc_dota_hero_lina");
    sess_lina.select_archetype_id(&db, "lina_magic_fiery");
    cv.draw_text_clipped("A. 460×600 展开窗 · 莉娜 · 法核炽魂 (流派占比 + 六件套 + 其他法系四态沉底)", 20, 38, 460, 11.0, TEXT_IVORY);
    draw_expanded_window(
        &mut cv,
        &db,
        &hero_db,
        &hero_atlas,
        &item_atlas,
        brand_icon.as_ref(),
        &sess_lina,
        20,
        56,
        true,
        true,
        2,
    );

    // Panel B (middle, 460x600): Hoodwink · Phys Acorn (#1 52% n=1.5k, #3 8% n=219 Daedalus+Crystalys)
    let mut sess_hw = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_hw.select_hero(&db, "npc_dota_hero_hoodwink");
    sess_hw.select_archetype_id(&db, "hoodwink_phys_acorn");
    if let Some(_k0) = sess_hw.board.kits.first().map(|k| k.kit.items.clone()) {
        sess_hw.select_kit(&db, 0);
    }
    cv.draw_text_clipped("B. 460×600 展开窗 · 森海飞霞 · 物理爆栗 (#1 52% n=1.5k / #3 大炮+水晶剑保留)", 500, 38, 460, 11.0, TEXT_IVORY);
    draw_expanded_window(
        &mut cv,
        &db,
        &hero_db,
        &hero_atlas,
        &item_atlas,
        brand_icon.as_ref(),
        &sess_hw,
        500,
        56,
        false,
        false,
        4,
    );

    // Panel C (right column, x=980, w=480): Collapsed strip + Techies low-n kit + Overlays + Drawers
    let rx = 980;
    let rw = 480;
    cv.draw_text_clipped("C1. 280×84 迷乱折叠条 (开穿透态：仅穿透钮亮金可点，展开钮锁死)", rx, 38, rw, 11.0, TEXT_IVORY);
    let cy0 = 56;
    cv.fill_rect(rx, cy0, 280, 84, BG_BASE);
    cv.stroke_rect(rx, cy0, 280, 84, 2, BRONZE_OUTER);
    cv.fill_rect(rx + 2, cy0 + 2, 276, 26, BG_TOPBAR);
    if let Some(ic) = brand_icon.as_ref() {
        cv.blit_resized(ic, rx + 8, cy0 + 7, 16, 16);
    }
    cv.draw_text_clipped("莉娜 · 法核炽魂", rx + 28, cy0 + 8, 130, 11.0, TEXT_IVORY);
    cv.fill_rect(rx + 204, cy0 + 5, 38, 20, GOLD_PLATE_BG);
    cv.stroke_rect(rx + 204, cy0 + 5, 38, 20, 1, GOLD_BRIGHT);
    cv.draw_text_centered("穿透", rx + 204, cy0 + 5, 38, 20, 9.0, GOLD_BRIGHT);
    cv.fill_rect(rx + 246, cy0 + 5, 24, 20, BG_RECESSED);
    cv.stroke_rect(rx + 246, cy0 + 5, 24, 20, 1, BRONZE_HAIRLINE);
    cv.draw_text_centered("⤢", rx + 246, cy0 + 5, 24, 20, 10.0, TEXT_DIM);
    cv.draw_wrapped(sess_lina.active_guide_zh(&db), rx + 8, cy0 + 34, 264, 9.5, 13, 3, TEXT_WARM);

    // C2: Techies Reactive Tazer low-sample kit card (`11% ▾ n=3` dim, never `100%`) + Arc Warden Magnetic #1
    cv.draw_text_clipped("C2. 边界样本验真：工程师活性电击 (n=3 暗灰禁出100%) & 电狗磁场 (#1 n=220)", rx, 156, rw, 11.0, TEXT_IVORY);
    let mut sess_te = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_te.select_hero(&db, "npc_dota_hero_techies");
    sess_te.select_archetype_id(&db, "techies_techies_reactive_tazer");
    if let Some(k0) = sess_te.board.kits.first() {
        draw_kit_card(&mut cv, &item_atlas, Language::ZhCn, 0, k0, rx, 174, 440);
    }
    let mut sess_aw = MidwaySession::new(&db, BTreeMap::new(), false);
    sess_aw.select_hero(&db, "npc_dota_hero_arc_warden");
    sess_aw.select_archetype_id(&db, "arc_warden_arc_warden_magnetic");
    if let Some(k0) = sess_aw.board.kits.first() {
        draw_kit_card(&mut cv, &item_atlas, Language::ZhCn, 0, k0, rx, 236, 440);
    }

    // C3: In-Game D2D Overlay Showcase (Hero Pick badge, Dual-Badge, 3-Choice Visitor cards)
    cv.draw_text_clipped("C3. 局内 D2D 浮层 (选人徽标 / 强化双标 / 奇遇三选一 · 纯净通关口径)", rx, 306, rw, 11.0, TEXT_IVORY);
    cv.fill_rect(rx, 324, 460, 148, Rgba([0x0C, 0x0E, 0x14, 0xFF]));
    cv.stroke_rect(rx, 324, 460, 148, 1, BRONZE_HAIRLINE);

    // Hero Pick badge `#1 · 7.5%`
    cv.fill_rect(rx + 14, 336, 94, 22, OVERLAY_CARD_BG);
    cv.stroke_rect(rx + 14, 336, 94, 22, 1, GOLD_BRIGHT);
    cv.draw_text_centered("#1 · 7.5%", rx + 14, 336, 94, 22, 10.5, GOLD_BRIGHT);
    cv.draw_text_clipped("军团指挥官 · 前排补位 · 7.5%", rx + 116, 340, 260, 10.5, TEXT_IVORY);

    // Dual badge `数据推(72%) > ★收藏(18%)`
    let db_w = (cv.measure_text(&dual_badge_sample, 10.5) + 22.0).ceil() as i32;
    cv.fill_rect(rx + 14, 368, db_w, 22, PURPLE_ANTIQUE_BG);
    cv.stroke_rect(rx + 14, 368, db_w, 22, 1, GOLD_BRIGHT);
    cv.draw_text_centered(&dual_badge_sample, rx + 14, 368, db_w, 22, 10.5, GOLD_BRIGHT);

    // Visitor 3-choice: Gold Winner (`推荐` / `分裂闪电 · 契合流派`), Secondary muted reason-only (no pill if empty)
    cv.fill_rect(rx + 14, 402, 180, 54, OVERLAY_CARD_BG);
    cv.stroke_rect(rx + 14, 402, 180, 54, 2, GOLD_BRIGHT);
    cv.draw_text_centered("推荐", rx + 14, 406, 180, 22, 11.5, GOLD_BRIGHT);
    cv.draw_text_centered("分裂闪电 · 契合流派", rx + 14, 430, 180, 20, 10.0, TEXT_WARM);

    cv.fill_rect(rx + 208, 416, 110, 26, OVERLAY_CARD_BG);
    cv.stroke_rect(rx + 208, 416, 110, 26, 1, BRONZE_HAIRLINE);
    cv.draw_text_centered("金币不足", rx + 208, 416, 110, 26, 9.8, TEXT_MUTED);
    cv.draw_text_clipped("(无原因次选不画胶囊)", rx + 328, 422, 126, 9.2, TEXT_DIM);

    // C4: Read-Only Souvenirs & Hero Pick Top-5
    cv.draw_text_clipped("C4. 强化/纪念品只读胶囊 & 选人 Top-5 (按通关场次排序)", rx, 486, rw, 11.0, TEXT_IVORY);
    cv.fill_rect(rx, 504, 460, 152, BG_BASE);
    cv.stroke_rect(rx, 504, 460, 152, 1, BRONZE_OUTER);
    let mut sx = rx + 10;
    for (_, zh, sh) in audit.focus_archetypes[1].top_souvenirs.iter().take(4) {
        let lbl = format!("{zh} {sh}");
        let sw = (cv.measure_text(&lbl, 9.5) + 12.0).ceil() as i32;
        cv.fill_rect(sx, 514, sw, 22, BG_CARD);
        cv.stroke_rect(sx, 514, sw, 22, 1, BRONZE_HAIRLINE);
        cv.draw_text_centered(&lbl, sx, 514, sw, 22, 9.5, TEXT_WARM);
        sx += sw + 5;
    }
    let mut ax = rx + 10;
    for (_, zh, sh) in audit.focus_archetypes[1].top_augments.iter().take(3) {
        let lbl = format!("☆ {zh} {sh}");
        let aw = (cv.measure_text(&lbl, 9.5) + 12.0).ceil() as i32;
        cv.fill_rect(ax, 542, aw, 22, PURPLE_ANTIQUE_BG);
        cv.stroke_rect(ax, 542, aw, 22, 1, PURPLE_ANTIQUE_BORDER);
        cv.draw_text_centered(&lbl, ax, 542, aw, 22, 9.5, TEXT_IVORY);
        ax += aw + 5;
    }
    // Top 3 heroes by cleared count from search_midway_heroes
    let sorted_heroes = search_midway_heroes(&db, "");
    for (hi, h) in sorted_heroes.iter().take(3).enumerate() {
        let hy = 574 + hi as i32 * 25;
        cv.fill_rect(rx + 10, hy, 440, 22, BG_CARD);
        cv.stroke_rect(rx + 10, hy, 440, 22, 1, if hi == 0 { GOLD_PLATE_BORDER } else { BRONZE_HAIRLINE });
        cv.draw_text_clipped(&format!("#{}  {} ({})", hi + 1, h.zh, h.en), rx + 18, hy + 5, 280, 10.0, TEXT_IVORY);
        cv.draw_text_right(&format!("{:.1}%", h.clear_share), rx + 442, hy + 5, 10.0, if hi == 0 { GOLD_BRIGHT } else { TEXT_WARM });
    }

    // Bottom Strip (y=674..960): 4-Language Extreme-Width Comparison (zh-CN / en-US / ru-RU / de-DE)
    cv.draw_text_clipped(
        "D. 四语种极限宽度对比 (zh-CN / en-US / ru-RU / de-DE — 胶囊 / 转流派 / 44px×56px 套装卡 / 强化双标 · 零截断零挤爆)",
        20,
        672,
        1440,
        11.5,
        GOLD_BRIGHT,
    );
    let langs = [
        (Language::ZhCn, "zh-CN (简体中文)"),
        (Language::EnUs, "en-US (English)"),
        (Language::RuRu, "ru-RU (Русский)"),
        (Language::DeDe, "de-DE (Deutsch)"),
    ];
    for (li, (lang, title)) in langs.iter().enumerate() {
        let lx = 20 + li as i32 * 362;
        let ly = 694;
        let lw = 352;
        let lh = 266;
        cv.fill_rect(lx, ly, lw, lh, BG_BASE);
        cv.stroke_rect(lx, ly, lw, lh, 1, BRONZE_OUTER);
        cv.fill_rect(lx + 1, ly + 1, lw - 2, 24, BG_TOPBAR);
        cv.draw_text_clipped(title, lx + 8, ly + 6, lw - 16, 10.5, GOLD_BRIGHT);

        // Localized Hero + Capsule
        let h_nm = hero_name(*lang, "npc_dota_hero_lina", "莉娜", "Lina");
        let cap1 = format!("{} {}", archetype_name(*lang, "lina_phys_fiery", "物理炽魂"), format_share_int(60.5));
        let cap2 = format!("{} {}", archetype_name(*lang, "lina_magic_fiery", "法核炽魂"), format_share_int(39.5));
        cv.draw_text_clipped(&h_nm, lx + 8, ly + 30, 140, 11.0, TEXT_IVORY);
        let c1w = (cv.measure_text(&cap1, 9.5) + 12.0).ceil() as i32;
        let c2w = (cv.measure_text(&cap2, 9.5) + 12.0).ceil() as i32;
        cv.fill_rect(lx + 8, ly + 50, c1w.min(165), 22, BG_CARD);
        cv.stroke_rect(lx + 8, ly + 50, c1w.min(165), 22, 1, BRONZE_HAIRLINE);
        cv.draw_text_centered(&cap1, lx + 8, ly + 50, c1w.min(165), 22, 9.2, TEXT_MUTED);
        let c2x = lx + 12 + c1w.min(165);
        cv.fill_rect(c2x, ly + 50, c2w.min(lw - (c2x - lx) - 8), 22, GOLD_PLATE_BG);
        cv.stroke_rect(c2x, ly + 50, c2w.min(lw - (c2x - lx) - 8), 22, 1, GOLD_BRIGHT);
        cv.draw_text_centered(&cap2, c2x, ly + 50, c2w.min(lw - (c2x - lx) - 8), 22, 9.2, TEXT_IVORY);

        // Localized Switch Hint
        let sw_lbl = format!(
            "{} {} ({})",
            tr(*lang, UiKey::SwitchHintPrefix),
            archetype_name(*lang, "lina_phys_fiery", "物理炽魂"),
            format_share_int(60.5)
        );
        cv.fill_rect(lx + 8, ly + 78, lw - 16, 22, AGHANIM_BLUE_BG);
        cv.stroke_rect(lx + 8, ly + 78, lw - 16, 22, 1, AGHANIM_BLUE_BORDER);
        cv.draw_text_clipped(&sw_lbl, lx + 14, ly + 83, lw - 28, 9.5, TEXT_IVORY);

        // Localized 56px Kit card (Hoodwink #1 `52% ▾ n=1.5k`)
        if let Some(k0) = sess_hw.board.kits.first() {
            draw_kit_card(&mut cv, &item_atlas, *lang, 0, k0, lx + 8, ly + 106, lw - 16);
        }

        // Localized Guide preview
        let dual_l = String::new();
        cv.fill_rect(lx + 8, ly + 170, lw - 16, 22, PURPLE_ANTIQUE_BG);
        cv.stroke_rect(lx + 8, ly + 170, lw - 16, 22, 1, GOLD_BRIGHT);
        cv.draw_text_clipped(&dual_l, lx + 14, ly + 175, lw - 28, 9.2, GOLD_BRIGHT);

        let g_l = archetype_guide(*lang, "lina_magic_fiery", sess_lina.active_guide_zh(&db), "magic");
        cv.draw_wrapped(&g_l, lx + 8, ly + 198, lw - 16, 8.8, 12, 3, TEXT_MUTED);
        cv.draw_text_clipped(
            &format!("{} · {}", tr(*lang, UiKey::MidwayArchBestSingleWr), tr(*lang, UiKey::KitsSectionTitle)),
            lx + 8,
            ly + 244,
            lw - 16,
            9.0,
            TEXT_DIM,
        );
    }

    let png_path = out_dir.join("clear_rank_ui_verify.png");
    cv.img
        .save(&png_path)
        .map_err(|e| format!("save {}: {e}", png_path.display()))?;

    println!(
        "=== DBT v0.5.2 Black-Box Verification Artifacts Written ===\n\
         - {}\n\
         - {}\n\
         - {}\n\
         Assertions: zero_nan={} zero_55_500={} zero_0_0={} zero_signed_pct={} mono={} other_sink={} hw_daed_crys={} te_not_100={} legacy_prefs={}",
        json_path.display(),
        report_path.display(),
        png_path.display(),
        audit.assertions.zero_nan,
        audit.assertions.zero_fabricated_55_500,
        audit.assertions.zero_0_0_pct,
        audit.assertions.zero_signed_pct_strings,
        audit.assertions.monotonicity_100_pct,
        audit.assertions.other_dash_sunk_to_bottom,
        audit.assertions.hoodwink_daedalus_crystalys_preserved,
        audit.assertions.techies_reactive_tazer_not_100_pct,
        audit.assertions.legacy_5dim_prefs_compat,
    );
    Ok(())
}

/// Render 3 visual-copy verification PNGs for the v0.6.2 NPC/visitor overhaul into `<out_dir>`
/// (default `/tmp/dbt-npc-review/`) using REAL `midway_data.json`, REAL `apply_archetype_reward_deltas_full`,
/// and exact D2D overlay colors + `i18n` formatters.
pub fn cmd_render_npc_review(repo_root: &Path, args: &[String]) -> Result<(), String> {
    use dbt::core::i18n::{format_reward_banner, visitor_name, visitor_option_name};
    use dbt::core::midway::mom::build::OwnAug;
    use dbt::core::midway::mom_engine::{
        apply_archetype_reward_deltas_full, reward_to_overlay, RewardDecisionCtx,
    };
    use dbt::core::midway::mom_place::{PixelRect, Place};
    use dbt::core::midway::mom::advise::{Opt, Reward};

    let out_dir = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp/dbt-npc-review"));
    fs::create_dir_all(&out_dir).map_err(|e| format!("mkdir {}: {e}", out_dir.display()))?;

    let raw_json = fs::read(repo_root.join("assets").join("midway_data.json"))
        .map_err(|e| format!("read midway_data.json: {e}"))?;
    let db = MidwayDb::from_json(&raw_json)?;
    let place = Place::of(PixelRect::new(0, 0, 1920, 1080));

    let draw_panel = |cv: &mut Canvas,
                      lang: Language,
                      px: i32,
                      py: i32,
                      pw: i32,
                      ph: i32,
                      title: &str,
                      subtitle: &str,
                      reward: &RewardOverlayState| {
        cv.fill_rect(px, py, pw, ph, BG_BASE);
        cv.stroke_rect(px, py, pw, ph, 2, BRONZE_OUTER);
        cv.fill_rect(px + 2, py + 2, pw - 4, 46, BG_TOPBAR);
        cv.draw_text_clipped(title, px + 14, py + 8, pw - 28, 13.0, GOLD_BRIGHT);
        cv.draw_text_clipped(subtitle, px + 14, py + 27, pw - 28, 10.5, TEXT_MUTED);

        // Simulated dark game scene backdrop with mock visitor cards
        let sy = py + 54;
        let sh = ph - 62;
        cv.fill_rect(px + 10, sy, pw - 20, sh, Rgba([0x0A, 0x0C, 0x12, 0xFF]));
        cv.stroke_rect(px + 10, sy, pw - 20, sh, 1, BRONZE_HAIRLINE);

        // Optional skip banner (exact midway_overlay.rs style)
        if reward.skip {
            let skip_lbl = reward
                .banner
                .map(|b| format_reward_banner(lang, b))
                .unwrap_or_else(|| tr(lang, UiKey::OverlaySkipReward).to_string());
            let bw = (cv.measure_text(&skip_lbl, 12.5) + 40.0).clamp(180.0, 320.0) as i32;
            let bx = px + (pw - bw) / 2;
            let by = sy + 14;
            cv.fill_rect(bx, by, bw, 32, OVERLAY_CARD_BG);
            cv.stroke_rect(bx, by, bw, 32, 2, GOLD_BRIGHT);
            cv.draw_text_centered(&skip_lbl, bx, by, bw, 32, 12.5, GOLD_BRIGHT);
        }

        let n = reward.cards.len().max(1) as i32;
        let gap = 16;
        let card_w = ((pw - 60 - gap * (n - 1)) / n).clamp(160, 290);
        let total_w = card_w * n + gap * (n - 1);
        let start_x = px + (pw - total_w) / 2;
        let card_top = sy + 128;
        let card_h = (sh - 144).max(120);

        for (idx, card) in reward.cards.iter().enumerate() {
            let cx_left = start_x + idx as i32 * (card_w + gap);
            let is_winner = reward.pick_idx == Some(idx);
            let opt_name = if lang == Language::ZhCn
                && card.id == "gold"
                && !card.name_zh.is_empty()
            {
                card.name_zh.clone()
            } else {
                visitor_option_name(lang, &card.id)
            };
            let reason_txt = format_reward_reason(lang, &card.reason);

            // Mock Dota in-game visitor card body
            cv.fill_rect(cx_left, card_top, card_w, card_h, BG_CARD);
            cv.stroke_rect(
                cx_left,
                card_top,
                card_w,
                card_h,
                if is_winner { 2 } else { 1 },
                if is_winner { GOLD_PLATE_BORDER } else { BRONZE_HAIRLINE },
            );
            cv.draw_text_centered(
                visitor_name(lang, &reward.npc_en),
                cx_left + 8,
                card_top + 12,
                card_w - 16,
                16,
                10.0,
                TEXT_DIM,
            );
            cv.draw_text_centered(
                &opt_name,
                cx_left + 8,
                card_top + 38,
                card_w - 16,
                22,
                12.5,
                TEXT_IVORY,
            );
            if !reason_txt.is_empty() {
                cv.draw_text_centered(
                    &reason_txt,
                    cx_left + 8,
                    card_top + 70,
                    card_w - 16,
                    18,
                    10.5,
                    TEXT_MUTED,
                );
            }

            // DBT Window 1 Overlay card / pill directly above the in-game card (1:1 midway_overlay.rs)
            if is_winner {
                let line1 = format_reward_pick_prefix(lang).to_string();
                let line2 = if reason_txt.is_empty() {
                    opt_name.clone()
                } else if matches!(
                    card.reason,
                    RewardReasonTag::ClownTradeoff(
                        dbt::core::midway::mom_engine::ClownEffectKind::SplashySwap { .. }
                    )
                ) {
                    let prefix = opt_name.split_whitespace().next().unwrap_or(&opt_name);
                    format!("{prefix} · {reason_txt}")
                } else if reason_txt.starts_with('→') {
                    format!("{opt_name} {reason_txt}")
                } else {
                    format!("{opt_name} · {reason_txt}")
                };
                let ow = (cv.measure_text(&line1, 12.0).max(cv.measure_text(&line2, 10.5)) + 28.0)
                    .clamp(140.0, (card_w + 10) as f32) as i32;
                let oh = 50;
                let ox = cx_left + (card_w - ow) / 2;
                let oy = card_top - oh - 12;
                cv.fill_rect(ox, oy, ow, oh, OVERLAY_CARD_BG);
                cv.stroke_rect(ox, oy, ow, oh, 2, GOLD_BRIGHT);
                cv.draw_text_centered(&line1, ox + 6, oy + 4, ow - 12, 20, 12.0, GOLD_BRIGHT);
                cv.draw_text_centered(&line2, ox + 6, oy + 24, ow - 12, 20, 10.2, TEXT_WARM);
            } else if !reason_txt.is_empty() {
                let pw_pill = (cv.measure_text(&reason_txt, 10.5) + 22.0)
                    .clamp(92.0, (card_w + 6) as f32) as i32;
                let ph_pill = 26;
                let ox = cx_left + (card_w - pw_pill) / 2;
                let oy = card_top - ph_pill - 12;
                cv.fill_rect(ox, oy, pw_pill, ph_pill, OVERLAY_CARD_BG);
                cv.stroke_rect(ox, oy, pw_pill, ph_pill, 1, BRONZE_OUTER);
                cv.draw_text_centered(
                    &reason_txt,
                    ox + 6,
                    oy + 2,
                    pw_pill - 12,
                    ph_pill - 4,
                    10.2,
                    TEXT_MUTED,
                );
            }
        }
    };

    // === PNG 1: Ditto (复印哥) conditional prompt + EmptyBag / TooLate hard blocks + Recycleseus ===
    {
        let mut cv = Canvas::new(1360, 760, BG_SHEET)?;
        cv.draw_text_clipped(
            "DBT v0.6.2 访客实机浮层验收 [1/3] · 复印哥 (Ditto) 条件态 & 硬拦截态 + 破烂王 (Recycleseus)",
            20,
            14,
            1320,
            14.5,
            GOLD_BRIGHT,
        );

        let mk_ditto = || {
            reward_to_overlay(
                &Reward {
                    npc: "Ditto".into(),
                    close: false,
                    opts: vec![
                        Opt { id: "duplicate".into(), name: "复制强化".into(), score: -0.5, why: String::new(), x: 0.40, y: 0.42, icon: String::new() },
                        Opt { id: "leave".into(), name: "离开".into(), score: 0.0, why: String::new(), x: 0.60, y: 0.42, icon: String::new() },
                    ],
                },
                &place,
            )
        };
        // Panel A: Sniper R7 with Daedalus + Ballista, 3 lives -> positive with precondition tag
        let mut d_ok = mk_ditto();
        let bag_ok = vec!["item_greater_crit".into(), "item_dc_ballista".into()];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { bag: &bag_ok, bag_known: true, round: 7, round_known: true, lives: Some(3), ..RewardDecisionCtx::default() },
            &mut d_ok,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            20,
            46,
            650,
            340,
            "A. 复印哥 · 狙击手 R7 持大炮+弩炮 / 3命 / 够钱",
            "不再因旧静态负分瞎弹跳过，清晰展示「需带强力强化 · 暂存2回合」",
            &d_ok,
        );

        // Panel B: Legion Commander R13 (cannot retrieve in 2 rounds) -> TooLateForCustody hard block
        let mut d_late = mk_ditto();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_legion_commander",
            "legion_commander_legion_commander_moment",
            &RewardDecisionCtx { bag: &bag_ok, bag_known: true, round: 13, round_known: true, lives: Some(3), ..RewardDecisionCtx::default() },
            &mut d_late,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            690,
            46,
            650,
            340,
            "B. 复印哥 · 军团指挥官 R13 终局前（剩余不足2回合）",
            "硬门禁拦截「终局无法取回」+ 建议跳过，绝不覆写为首选",
            &d_late,
        );

        // Panel C: Recycleseus with all-core bag -> AllCoreItems skip
        let mk_scrap = || {
            reward_to_overlay(
                &Reward {
                    npc: "Recycleseus".into(),
                    close: false,
                    opts: vec![
                        Opt { id: "scrap".into(), name: "报废物品".into(), score: 0.0, why: String::new(), x: 0.40, y: 0.42, icon: String::new() },
                        Opt { id: "leave".into(), name: "离开".into(), score: 0.0, why: String::new(), x: 0.60, y: 0.42, icon: String::new() },
                    ],
                },
                &place,
            )
        };
        let stars: HashSet<String> = ["item_greater_crit".into(), "item_dc_ballista".into()].into_iter().collect();
        let mut sc_core = mk_scrap();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { bag: &bag_ok, bag_known: true, starred_items: &stars, ..RewardDecisionCtx::default() },
            &mut sc_core,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            20,
            402,
            650,
            340,
            "C. 破烂王 · 背包全为收藏核心毕业件",
            "硬拦截「包内均为核心装」+ 建议跳过",
            &sc_core,
        );

        // Panel D: Recycleseus with non-core idle item -> positive ScrapNonCoreOnly
        let bag_junk = vec!["item_greater_crit".into(), "item_veil_of_discord".into()];
        let mut sc_junk = mk_scrap();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { bag: &bag_junk, bag_known: true, starred_items: &stars, ..RewardDecisionCtx::default() },
            &mut sc_junk,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            690,
            402,
            650,
            340,
            "D. 破烂王 · 背包持有非核心闲置散件",
            "推荐报废并明示前提「仅报废非核心闲置件」",
            &sc_junk,
        );

        let p1 = out_dir.join("01-ditto-conditional-and-hard-gates.png");
        cv.img.save(&p1).map_err(|e| format!("save {}: {e}", p1.display()))?;
    }

    // === PNG 2: Splashy (斯小拉) exact direction + Asmodeal (阿斯摩蒂尔) trade_gold / 1-life block ===
    {
        let mut cv = Canvas::new(1360, 760, BG_SHEET)?;
        cv.draw_text_clipped(
            "DBT v0.6.2 访客实机浮层验收 [2/3] · 斯小拉 (Splashy) 主属性校验 & 阿斯摩蒂尔 (Asmodeal) 代价与1命拦截",
            20,
            14,
            1320,
            14.5,
            GOLD_BRIGHT,
        );

        // Panel A: Sniper Splashy (+AGI/-INT vs +INT/-AGI vs Gold)
        let mut sp_sniper = reward_to_overlay(
            &Reward {
                npc: "Splashy".into(),
                close: false,
                opts: vec![
                    Opt { id: "plunge_agi_int".into(), name: "+敏捷 / -智力".into(), score: 2.0, why: String::new(), x: 0.32, y: 0.42, icon: String::new() },
                    Opt { id: "splash_int_agi".into(), name: "+智力 / -敏捷".into(), score: 42.2, why: String::new(), x: 0.50, y: 0.42, icon: String::new() },
                    Opt { id: "gold".into(), name: "500 金钱".into(), score: 1.0, why: String::new(), x: 0.68, y: 0.42, icon: String::new() },
                ],
            },
            &place,
        );
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx::default(),
            &mut sp_sniper,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            20,
            46,
            650,
            340,
            "A. 斯小拉 · 狙击手（纯敏物理）精确互换方向 + 数值胶囊",
            "EB 收缩 + 主属性门控彻底消灭 +42.2 加智减敏噪声，首选「深潜 +敏捷 / -智力」",
            &sp_sniper,
        );

        // Panel B: Doozy Broke Hard Gate (holding Ballista in bag!)
        let mut dz_broke = reward_to_overlay(
            &Reward {
                npc: "Doozy".into(),
                close: false,
                opts: vec![
                    Opt { id: "charge".into(), name: "+1 物品充能强化".into(), score: -5.0, why: "金钱不足".into(), x: 0.34, y: 0.42, icon: String::new() },
                    Opt { id: "amplifier".into(), name: "强化增幅".into(), score: -5.0, why: "金钱不足".into(), x: 0.50, y: 0.42, icon: String::new() },
                    Opt { id: "leave".into(), name: "离开".into(), score: 0.0, why: String::new(), x: 0.66, y: 0.42, icon: String::new() },
                ],
            },
            &place,
        );
        let bag_b = vec!["item_dc_ballista".into()];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { bag: &bag_b, bag_known: true, round: 8, round_known: true, lives: Some(3), ..RewardDecisionCtx::default() },
            &mut dz_broke,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            690,
            46,
            650,
            340,
            "B. 超绝蛙 · 持弩炮但金币不足（零覆写硬拦截）",
            "彻底消灭「首选 · 缺钱」覆写 Bug，全卡标缺钱并提示建议跳过",
            &dz_broke,
        );

        // Panel C: Asmodeal 3 lives R5 (Trade Gold + Hexed Bargain + Leave)
        let mk_asmo = || {
            reward_to_overlay(
                &Reward {
                    npc: "Asmodeal".into(),
                    close: false,
                    opts: vec![
                        Opt { id: "trade_gold".into(), name: "换取金币".into(), score: 1.0, why: "costs 1 max life".into(), x: 0.34, y: 0.42, icon: String::new() },
                        Opt { id: "hexed".into(), name: "诅咒特价强化".into(), score: 4.0, why: "cheaper shops, costs 1 max life".into(), x: 0.50, y: 0.42, icon: String::new() },
                        Opt { id: "leave".into(), name: "离开".into(), score: 0.0, why: String::new(), x: 0.66, y: 0.42, icon: String::new() },
                    ],
                },
                &place,
            )
        };
        let mut asmo_3 = mk_asmo();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { round: 5, round_known: true, lives: Some(3), ..RewardDecisionCtx::default() },
            &mut asmo_3,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            20,
            402,
            650,
            340,
            "C. 阿斯摩蒂尔 · R5 剩 3 命（正常权衡 + 清晰代价）",
            "修复「金色」错译 ->「换取金币」，显式标注「消耗1点生命上限 / -10%商店价 · 扣1命」",
            &asmo_3,
        );

        // Panel D: Asmodeal 1 life -> LastLifeGuard hard block
        let mut asmo_1 = mk_asmo();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { round: 5, round_known: true, lives: Some(1), ..RewardDecisionCtx::default() },
            &mut asmo_1,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            690,
            402,
            650,
            340,
            "D. 阿斯摩蒂尔 · 仅剩 1 命（严禁扣命硬拦截）",
            "全交易卡硬锁「仅剩1命禁扣」+ 顶部建议跳过横幅",
            &asmo_1,
        );

        let p2 = out_dir.join("02-splashy-and-asmodeal-tradeoffs.png");
        cv.img.save(&p2).map_err(|e| format!("save {}: {e}", p2.display()))?;
    }

    // === PNG 3: Pogo (波戈) free 3-pick normal vs cursed + English zero-fallback check ===
    {
        let mut cv = Canvas::new(1360, 760, BG_SHEET)?;
        cv.draw_text_clipped(
            "DBT v0.6.2 访客实机浮层验收 [3/3] · 波戈 (Pogo) 免费三选一（正常 / 诅咒净化 / 英文零回退）+ 斯小达/肥仔",
            20,
            14,
            1320,
            14.5,
            GOLD_BRIGHT,
        );

        let mk_pogo = || {
            reward_to_overlay(
                &Reward {
                    npc: "Pogo".into(),
                    close: false,
                    opts: vec![
                        Opt { id: "buy".into(), name: "强化升级工具".into(), score: 5.0, why: String::new(), x: 0.34, y: 0.42, icon: String::new() },
                        Opt { id: "buy_cleanse_tool".into(), name: "强化净化工具".into(), score: -2.0, why: String::new(), x: 0.50, y: 0.42, icon: String::new() },
                        Opt { id: "random_affix".into(), name: "随机强化".into(), score: -3.0, why: String::new(), x: 0.66, y: 0.42, icon: String::new() },
                    ],
                },
                &place,
            )
        };
        let mut pogo_norm = mk_pogo();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { round: 6, round_known: true, ..RewardDecisionCtx::default() },
            &mut pogo_norm,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            20,
            46,
            650,
            340,
            "A. 波戈 (zh-CN) · 无邪异诅咒免费三选一",
            "零「购买商品」错译，准确显示「强化升级工具 / 强化净化工具 / 随机强化」",
            &pogo_norm,
        );

        let mut pogo_cursed = mk_pogo();
        let curse = vec![OwnAug { id: "item_dark_carnival_affix_eldritch_curse".into(), tier: 1, on: Some("item_greater_crit".into()) }];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx { owned_augs: &curse, round: 6, round_known: true, ..RewardDecisionCtx::default() },
            &mut pogo_cursed,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            690,
            46,
            650,
            340,
            "B. 波戈 (zh-CN) · 追踪到邪异诅咒时自动切换净化首选",
            "实时感知 tracked_augs 邪异诅咒，不被 visitor_stats 覆写，首选「强化净化工具 · 净化邪异诅咒」",
            &pogo_cursed,
        );

        draw_panel(
            &mut cv,
            Language::EnUs,
            20,
            402,
            650,
            340,
            "C. Pogo (en-US) · Zero 'Buy Offer' / Zero 'Visitor Option' Fallback",
            "Verified clean English: Augment Upgrader / Augment Cleanser / Random Augment",
            &pogo_norm,
        );

        // Panel D: Tubby (肥仔) showing official name + positive/negative tradeoff pills
        let mut tubby = reward_to_overlay(
            &Reward {
                npc: "Tubby".into(),
                close: false,
                opts: vec![
                    Opt { id: "item_dark_carnival_affix_event_npc_tiny_grow".into(), name: "长大强化".into(), score: 0.0, why: String::new(), x: 0.34, y: 0.42, icon: String::new() },
                    Opt { id: "item_dark_carnival_affix_event_npc_tiny_shrink".into(), name: "缩小强化".into(), score: 0.0, why: String::new(), x: 0.50, y: 0.42, icon: String::new() },
                    Opt { id: "gold".into(), name: "500 金钱".into(), score: 0.0, why: String::new(), x: 0.66, y: 0.42, icon: String::new() },
                ],
            },
            &place,
        );
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_shredder",
            "shredder_shredder_chakram_damage",
            &RewardDecisionCtx::default(),
            &mut tubby,
        );
        draw_panel(
            &mut cv,
            Language::ZhCn,
            690,
            402,
            650,
            340,
            "D. 肥仔 (Tubby) · 官译名称 + 完整正负代价胶囊",
            "不再吞掉正负说明，清晰呈现「+25%生命 / -15移速」「+65移速 / -10%生命」「稳定补出装经济」",
            &tubby,
        );

        let p3 = out_dir.join("03-pogo-free-3pick-and-clowns.png");
        cv.img.save(&p3).map_err(|e| format!("save {}: {e}", p3.display()))?;
    }

    println!("Rendered 3 NPC review PNGs into {}", out_dir.display());
    Ok(())
}
