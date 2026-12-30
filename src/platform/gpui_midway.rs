//! Mode 2 (Midway of Madness) GPUI view — Forged Bronze Theater.
//!
//! Full 100% parity with all 18 existing Window 2 features PLUS the V2b 26px collapsible
//! Core Augments micro-bar (`MidwayCoreAugmentsTitle`).
//!
//! Invariants strictly preserved:
//! - Complete 6-slot kits (`1..=8`) always preserved in Window 2.
//! - ZERO shop-action text (`【本店行动】` or 4-color legend) inside Window 2: players make
//!   in-shop buy/roll/pin decisions directly on the game canvas via Window 1.
//! - Zero bare CJK strings (all localized via `crate::core::i18n`); zero Emoji (vector SVG only).

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{
    div, img, prelude::FluentBuilder, px, rgba, AnyElement, App, Div, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use crate::core::gsi::GamePhase;
use crate::core::i18n::{
    affix_name_by_id, archetype_guide, archetype_name, format_miss_drop, format_visitor_custody,
    hero_name, item_name, skill_target_display_name, souvenir_name, tr, Language, UiKey,
};
use crate::core::midway::augment::{effective_skill_profile, is_augment_starred};
use crate::core::midway::data::{ItemCategory, KitTier, MidwayDb, SkillAffinity};
use crate::core::midway::recipe::{CraftNode, CraftTree};
use crate::core::midway::recommend::{
    item_matches_other_category, OtherCategory, RecommendedItem, RecommendedKit,
};
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::{HeroDb, MidwayStarDim};
use crate::core::ui_nav::{
    HoverTone, MIDWAY_ARCH_CAPSULE_H_DIP, MIDWAY_DRAWER_MAX_H_DIP, MIDWAY_KIT_ICON_PX,
    MIDWAY_KIT_NAME_FONT_PX, MIDWAY_KIT_ROW_H_DIP, MIDWAY_MICRO_BAR_H_DIP,
};
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_theme::{
    forged_interactive, icons, section_eyebrow, svg_icon, ForgedPalette, FONT_SANS, FONT_SERIF,
};

/// Mutually exclusive on-demand drawer tab below the 26px 3-in-1 micro-bar (`<= 76px`, auto-collapsed in combat).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MidwayDrawerTab {
    #[default]
    None,
    Augments,
    SkillPrio,
    Souvenirs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidwayAction {
    OpenHeroPicker,
    CloseHeroPicker,
    SelectHero(String),
    ToggleHeroStar(String),
    BackToHeroPicks,
    SelectArchetype(String),
    ToggleArchetypeStar(String),
    AcceptSwitchHint,
    DismissSwitchHint,
    ToggleDrawerTab(MidwayDrawerTab),
    ToggleAugmentStar(String),
    PromoteSkillPrio(String),
    ToggleArchSouvenirStar(String),
    ToggleGlobalSouvenirStar(String),
    ResetDimStars(MidwayStarDim),
    ResetArchStars,
    ToggleKitStar([String; 6]),
    ToggleExpandKit(usize),
    ToggleItemStar(String),
    ToggleExpandItem(String),
    CycleRecipeVariant(String),
    ToggleShowOther,
    SelectOtherCategory(OtherCategory),
}

pub struct MidwayViewProps<'a> {
    pub lang: Language,
    pub hero_db: &'a HeroDb,
    pub midway_db: &'a MidwayDb,
    pub session: &'a MidwaySession,
    pub assets: &'a Arc<GpuiAssetCache>,
    pub active_drawer: MidwayDrawerTab,
    pub hero_picker_open: bool,
    pub hero_query: &'a str,
    pub hero_search_input: &'a Entity<InputState>,
}

fn resolve_hero_id(hero_db: &HeroDb, npc: &str) -> Option<u16> {
    hero_db.hero_id_by_npc(npc)
}

fn hero_display_name(lang: Language, db: &MidwayDb, npc: &str) -> String {
    if let Some(h) = db.hero(npc) {
        hero_name(lang, &h.npc, &h.zh, &h.en)
    } else {
        npc.trim_start_matches("npc_dota_hero_").to_string()
    }
}

fn active_aug_stats<'a>(
    db: &'a MidwayDb,
    session: &MidwaySession,
) -> Option<&'a BTreeMap<String, f32>> {
    if session.selected_archetype_id.starts_with("neutral:") {
        db.neutral_archetype(&session.selected_archetype_id)
            .map(|n| &n.aug_stats)
    } else {
        db.build_archetype(&session.hero_npc, &session.selected_archetype_id)
            .map(|a| &a.aug_stats)
    }
}

fn active_souv_stats<'a>(
    db: &'a MidwayDb,
    session: &MidwaySession,
) -> Option<&'a BTreeMap<String, f32>> {
    if session.selected_archetype_id.starts_with("neutral:") {
        db.neutral_archetype(&session.selected_archetype_id)
            .map(|n| &n.souv_stats)
    } else {
        db.build_archetype(&session.hero_npc, &session.selected_archetype_id)
            .map(|a| &a.souv_stats)
    }
}

fn render_item_thumb_square(
    assets: &Arc<GpuiAssetCache>,
    icon_id: u16,
    size: f32,
    is_antique: bool,
    starred: bool,
    owned: bool,
    p: &ForgedPalette,
) -> Div {
    let border_col = if owned {
        p.radiant_green
    } else if starred {
        p.gold_bright
    } else if is_antique {
        p.purple_antique_border
    } else {
        p.bronze_hairline
    };
    let mut box_el = div()
        .relative()
        .w(px(size))
        .h(px(size))
        .rounded(px(2.0))
        .bg(if is_antique {
            p.purple_antique_bg
        } else {
            p.bg_recessed
        })
        .border_1()
        .border_color(border_col)
        .overflow_hidden()
        .flex_shrink_0();

    if let Some(im) = assets.item_icon(icon_id) {
        box_el = box_el.child(img(im).size_full());
    }
    if starred {
        box_el = box_el.child(
            div()
                .absolute()
                .top(px(0.5))
                .right(px(0.5))
                .w(px(9.0))
                .h(px(9.0))
                .rounded(px(1.5))
                .bg(rgba(0x100B18D8))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icons::STAR_FILLED, 7.5, p.gold_bright)),
        );
    }
    if owned {
        box_el = box_el.child(
            div()
                .absolute()
                .bottom(px(0.5))
                .right(px(0.5))
                .w(px(9.0))
                .h(px(9.0))
                .rounded(px(1.5))
                .bg(rgba(0x0E2418EC))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icons::CHECK, 7.5, p.radiant_green)),
        );
    }
    box_el
}

fn render_item_thumb(
    assets: &Arc<GpuiAssetCache>,
    icon_id: u16,
    size: f32,
    is_antique: bool,
    starred: bool,
    owned: bool,
    p: &ForgedPalette,
) -> Div {
    let border_col = if owned {
        p.radiant_green
    } else if starred {
        p.gold_bright
    } else if is_antique {
        p.purple_antique_border
    } else {
        p.bronze_hairline
    };
    let mut box_el = div()
        .relative()
        .w(px(size))
        .h(px(size * 0.74))
        .rounded(px(2.0))
        .bg(if is_antique {
            p.purple_antique_bg
        } else {
            p.bg_recessed
        })
        .border_1()
        .border_color(border_col)
        .overflow_hidden()
        .flex_shrink_0();

    if let Some(im) = assets.item_icon(icon_id) {
        box_el = box_el.child(img(im).size_full());
    }
    if starred {
        box_el = box_el.child(
            div()
                .absolute()
                .top(px(1.0))
                .right(px(1.0))
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(2.0))
                .bg(rgba(0x100B18CC))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icons::STAR_FILLED, 8.0, p.gold_bright)),
        );
    }
    if owned {
        box_el = box_el.child(
            div()
                .absolute()
                .bottom(px(1.0))
                .right(px(1.0))
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(2.0))
                .bg(rgba(0x0E2418E8))
                .flex()
                .items_center()
                .justify_center()
                .child(svg_icon(icons::CHECK, 8.0, p.radiant_green)),
        );
    }
    box_el
}

fn render_craft_tree_box<F>(
    lang: Language,
    db: &MidwayDb,
    item_id: &str,
    craft: &CraftTree,
    assets: &Arc<GpuiAssetCache>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let mut box_el = div()
        .w_full()
        .mt(px(4.0))
        .p(px(6.0))
        .bg(p.bg_recessed)
        .border_1()
        .border_color(p.bronze_hairline)
        .rounded(px(2.0))
        .flex()
        .flex_col()
        .gap(px(4.0));

    // Top row: recipe status + alt recipe variant toggle if multi-recipe
    let status_text = if craft.completed {
        tr(lang, UiKey::MidwayOwnedTag).to_string()
    } else if craft.antique_wait_shop_roll {
        tr(lang, UiKey::MidwayAntiqueReadyTag).to_string()
    } else {
        format!(
            "{} {}g",
            tr(lang, UiKey::MidwayGoldNeedPrefix),
            craft.remaining_gold_needed
        )
    };

    let mut header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if craft.completed {
                    p.radiant_green
                } else if craft.antique_wait_shop_roll {
                    p.purple_arcane
                } else {
                    p.gold_bright
                })
                .child(SharedString::from(status_text)),
        );

    if craft.variant_count > 1 {
        let iid = item_id.to_string();
        let d = dispatch.clone();
        header = header.child(
            forged_interactive(
                SharedString::from(format!("mw-alt-recipe-{item_id}")),
                HoverTone::Standard,
                p,
                move |_, w, cx| d(MidwayAction::CycleRecipeVariant(iid.clone()), w, cx),
            )
            .h(px(18.0))
            .px(px(6.0))
            .rounded(px(2.0))
            .bg(p.bg_card)
            .border_1()
            .border_color(p.bronze_hairline)
            .flex()
            .items_center()
            .gap(px(3.0))
            .text_size(px(9.5))
            .text_color(p.cyan_option)
            .child(svg_icon(icons::REFRESH, 9.0, p.cyan_option))
            .child(SharedString::from(format!(
                "{} {}/{}",
                tr(lang, UiKey::AltRecipe),
                craft.variant_index + 1,
                craft.variant_count
            ))),
        );
    }

    box_el = box_el.child(header);

    // Recursive node rows (depth-limited to 3 for clean compact display)
    fn render_node(
        lang: Language,
        db: &MidwayDb,
        node: &CraftNode,
        depth: usize,
        assets: &Arc<GpuiAssetCache>,
        p: &ForgedPalette,
        out: &mut Vec<Div>,
    ) {
        let indent = (depth as f32) * 12.0;
        let name = if node.is_recipe_scroll {
            tr(lang, UiKey::MidwayRecipeScroll).to_string()
        } else if let Some(it) = db.item(&node.item_id) {
            item_name(lang, &it.id, &it.zh, &it.en)
        } else {
            item_name(lang, &node.item_id, &node.zh, &node.item_id)
        };
        let mut row = div()
            .w_full()
            .pl(px(indent))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0));
        let mut left = div().flex().items_center().gap(px(5.0)).min_w(px(0.0));
        if let Some(im) = assets.item_icon(node.icon_id) {
            left = left.child(
                img(im)
                    .w(px(20.0))
                    .h(px(15.0))
                    .rounded(px(1.5))
                    .flex_shrink_0(),
            );
        }
        left = left.child(
            div()
                .text_size(px(10.0))
                .text_color(if node.owned {
                    p.radiant_green
                } else {
                    p.text_warm
                })
                .truncate()
                .child(SharedString::from(name)),
        );
        let right = if node.owned {
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .text_size(px(9.5))
                .text_color(p.radiant_green)
                .child(svg_icon(icons::CHECK, 9.0, p.radiant_green))
                .child(SharedString::from(tr(lang, UiKey::MidwayOwnedTag)))
        } else {
            div()
                .text_size(px(9.5))
                .text_color(p.text_muted)
                .child(SharedString::from(format!("{}g", node.cost)))
        };
        row = row.child(left).child(right);
        out.push(row);
        if depth < 2 && !node.owned {
            for ch in &node.children {
                render_node(lang, db, ch, depth + 1, assets, p, out);
            }
        }
    }

    if craft.root.children.is_empty() {
        box_el = box_el.child(
            div()
                .text_size(px(9.5))
                .text_color(p.text_dim)
                .child(SharedString::from(tr(lang, UiKey::MidwayBaseItemHint))),
        );
    } else {
        let mut rows = Vec::new();
        for ch in &craft.root.children {
            render_node(lang, db, ch, 0, assets, p, &mut rows);
        }
        box_el = box_el.children(rows);
    }

    box_el
}

fn render_three_in_one_micro_bar<F>(
    props: &MidwayViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let session = props.session;
    let db = props.midway_db;
    let active_tab = props.active_drawer;
    let starred_augs = session.current_starred_augments();
    let eff_profile = effective_skill_profile(
        db,
        &session.hero_npc,
        &session.selected_archetype_id,
        starred_augs,
    );

    // Collect & classify ALL available augments for the active archetype (never drop `delta <= 0.1`
    // or `OffBuildSkill` so any `affix_id` can be starred directly from the drawer).
    let mut ranked_augs: Vec<(String, SkillAffinity, f32)> = Vec::new();
    if let Some(aug_map) = active_aug_stats(db, session) {
        for (aug_id, &delta) in aug_map {
            let (aff, _) = db.classify_affix_affinity(
                &session.hero_npc,
                &session.selected_archetype_id,
                &eff_profile,
                aug_id,
            );
            ranked_augs.push((aug_id.clone(), aff, delta));
        }
    }
    ranked_augs.sort_by(|a, b| {
        let sa = is_augment_starred(db, &a.0, starred_augs);
        let sb = is_augment_starred(db, &b.0, starred_augs);
        let ta = match a.1 {
            SkillAffinity::CoreSkill => 0,
            SkillAffinity::SupportSkill => 1,
            SkillAffinity::OffBuildSkill => 2,
        };
        let tb = match b.1 {
            SkillAffinity::CoreSkill => 0,
            SkillAffinity::SupportSkill => 1,
            SkillAffinity::OffBuildSkill => 2,
        };
        sb.cmp(&sa)
            .then_with(|| ta.cmp(&tb))
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });

    let aug_star_cnt = starred_augs.len();
    let skill_prio_slice = session.current_skill_prio();
    let effective_skill_order = session.effective_skill_prio(db);
    let skill_order_str = effective_skill_order.join(">");
    let skill_custom = !skill_prio_slice.is_empty();
    let arch_souv_cnt = session.current_arch_souvenirs().len();
    let global_souv_cnt = session.midway_prefs.global_souvenirs.len();
    let souv_has_any = arch_souv_cnt > 0 || global_souv_cnt > 0;
    let souv_micro_label = match (arch_souv_cnt, global_souv_cnt) {
        (0, 0) => tr(lang, UiKey::MidwayMicroSouvLabel).to_string(),
        (a, 0) => format!("{}★{a}", tr(lang, UiKey::MidwayMicroSouvLabel)),
        (0, g) => format!("{}#{g}", tr(lang, UiKey::MidwayMicroSouvLabel)),
        (a, g) => format!("{}★{a}#{g}", tr(lang, UiKey::MidwayMicroSouvLabel)),
    };

    let d_aug_tab = dispatch.clone();
    let d_sk_tab = dispatch.clone();
    let d_sv_tab = dispatch.clone();

    let aug_btn = forged_interactive(
        "mw-micro-aug-tab",
        if active_tab == MidwayDrawerTab::Augments {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_aug_tab(MidwayAction::ToggleDrawerTab(MidwayDrawerTab::Augments), w, cx),
    )
    .h(px(20.0))
    .px(px(5.0))
    .rounded(px(2.0))
    .bg(if active_tab == MidwayDrawerTab::Augments {
        p.gold_plate_bg
    } else {
        p.bg_recessed
    })
    .border_1()
    .border_color(if active_tab == MidwayDrawerTab::Augments || aug_star_cnt > 0 {
        p.gold_plate_border
    } else {
        p.bronze_hairline
    })
    .flex()
    .items_center()
    .gap(px(3.0))
    .flex_shrink_0()
    .child(
        div()
            .text_size(px(9.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if aug_star_cnt > 0 || active_tab == MidwayDrawerTab::Augments {
                p.gold_bright
            } else {
                p.text_ivory
            })
            .child(SharedString::from(if aug_star_cnt > 0 {
                format!("{}★{aug_star_cnt}", tr(lang, UiKey::MidwayMicroAugLabel))
            } else {
                tr(lang, UiKey::MidwayMicroAugLabel).to_string()
            })),
    )
    .child(svg_icon(
        if active_tab == MidwayDrawerTab::Augments {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRON_DOWN
        },
        8.5,
        p.text_muted,
    ));

    let sk_btn = forged_interactive(
        "mw-micro-skill-tab",
        if active_tab == MidwayDrawerTab::SkillPrio {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_sk_tab(MidwayAction::ToggleDrawerTab(MidwayDrawerTab::SkillPrio), w, cx),
    )
    .h(px(20.0))
    .px(px(5.0))
    .rounded(px(2.0))
    .bg(if active_tab == MidwayDrawerTab::SkillPrio {
        p.gold_plate_bg
    } else {
        p.bg_recessed
    })
    .border_1()
    .border_color(if active_tab == MidwayDrawerTab::SkillPrio || skill_custom {
        p.gold_plate_border
    } else {
        p.bronze_hairline
    })
    .flex()
    .items_center()
    .gap(px(3.0))
    .flex_shrink_0()
    .child(
        div()
            .text_size(px(9.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if skill_custom || active_tab == MidwayDrawerTab::SkillPrio {
                p.gold_bright
            } else {
                p.text_warm
            })
            .child(SharedString::from(if skill_custom {
                format!(
                    "{} {skill_order_str}★",
                    tr(lang, UiKey::MidwayMicroSkillLabel)
                )
            } else {
                format!(
                    "{} {skill_order_str}",
                    tr(lang, UiKey::MidwayMicroSkillLabel)
                )
            })),
    );

    let sv_btn = forged_interactive(
        "mw-micro-souv-tab",
        if active_tab == MidwayDrawerTab::Souvenirs {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_sv_tab(MidwayAction::ToggleDrawerTab(MidwayDrawerTab::Souvenirs), w, cx),
    )
    .h(px(20.0))
    .px(px(5.0))
    .rounded(px(2.0))
    .bg(if active_tab == MidwayDrawerTab::Souvenirs {
        p.gold_plate_bg
    } else {
        p.bg_recessed
    })
    .border_1()
    .border_color(if active_tab == MidwayDrawerTab::Souvenirs || souv_has_any {
        p.gold_plate_border
    } else {
        p.bronze_hairline
    })
    .flex()
    .items_center()
    .gap(px(3.0))
    .flex_shrink_0()
    .child(
        div()
            .text_size(px(9.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if souv_has_any || active_tab == MidwayDrawerTab::Souvenirs {
                p.gold_bright
            } else {
                p.text_warm
            })
            .child(SharedString::from(souv_micro_label)),
    );

    // Compact right-side summary of starred/top core augment inside the same 26px bar
    let summary_text: String = if !starred_augs.is_empty() {
        starred_augs
            .iter()
            .take(2)
            .map(|entry| {
                if let Some(sk) = entry.strip_prefix("skill:") {
                    format!("★{}", skill_target_display_name(lang, db, sk))
                } else {
                    format!("★{}", affix_name_by_id(lang, entry))
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else if let Some((top_aug, _, delta)) = ranked_augs.first() {
        format!("{} +{delta:.0}%", affix_name_by_id(lang, top_aug))
    } else {
        String::new()
    };

    // Hard pixel lock: single-line `<= 26px` micro-bar
    let micro_bar = div()
        .w_full()
        .h(px(MIDWAY_MICRO_BAR_H_DIP))
        .px(px(5.0))
        .rounded(px(2.0))
        .bg(p.bg_elevated)
        .border_1()
        .border_color(if active_tab != MidwayDrawerTab::None {
            p.gold_plate_border
        } else {
            p.bronze_hairline
        })
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(aug_btn)
        .child(div().text_size(px(9.0)).text_color(p.text_dim).child("·"))
        .child(sk_btn)
        .child(div().text_size(px(9.0)).text_color(p.text_dim).child("·"))
        .child(sv_btn)
        .when(!summary_text.is_empty(), |el| {
            el.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(9.0))
                    .text_color(p.gold_bright)
                    .truncate()
                    .child(SharedString::from(summary_text)),
            )
        });

    let mut container = div().w_full().flex().flex_col().gap(px(3.0)).child(micro_bar);

    // On-demand mutex drawer (`<= 76px`, auto-collapsed in combat)
    if active_tab != MidwayDrawerTab::None {
        let mut drawer = div()
            .w_full()
            .max_h(px(MIDWAY_DRAWER_MAX_H_DIP))
            .overflow_hidden()
            .px(px(6.0))
            .py(px(4.0))
            .bg(p.bg_recessed)
            .border_1()
            .border_color(p.bronze_hairline)
            .rounded(px(2.0))
            .flex()
            .flex_col()
            .gap(px(4.0));

        match active_tab {
            MidwayDrawerTab::Augments => {
                // Row 1: ALL hero skill target star toggles (`CoreSkill` + `SupportSkill` + `OffBuildSkill`) + `[↺]`
                // so any non-default skill (57/68 archetypes) can be starred to promote to `CoreSkill`.
                let mut skill_keys: Vec<String> = Vec::new();
                for (sk, _) in &eff_profile.core_skills {
                    if !skill_keys.contains(sk) {
                        skill_keys.push(sk.clone());
                    }
                }
                for sk in &eff_profile.support_skills {
                    if !skill_keys.contains(sk) {
                        skill_keys.push(sk.clone());
                    }
                }
                for sk in &eff_profile.off_build_skills {
                    if !skill_keys.contains(sk) {
                        skill_keys.push(sk.clone());
                    }
                }
                let mut top_row = div()
                    .w_full()
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0));
                let mut sk_pills = div().flex_1().min_w(px(0.0)).flex().items_center().gap(px(3.0)).overflow_hidden();
                for (si, sk) in skill_keys.iter().take(5).enumerate() {
                    let key_id = format!("skill:{sk}");
                    let starred = starred_augs.iter().any(|x| x == &key_id);
                    let d_sk = dispatch.clone();
                    let label = skill_target_display_name(lang, db, sk);
                    sk_pills = sk_pills.child(
                        forged_interactive(
                            SharedString::from(format!("mw-drw-sk-{si}")),
                            if starred { HoverTone::Active } else { HoverTone::Standard },
                            p,
                            move |_, w, cx| d_sk(MidwayAction::ToggleAugmentStar(key_id.clone()), w, cx),
                        )
                        .h(px(20.0))
                        .px(px(5.0))
                        .rounded(px(2.0))
                        .bg(if starred { p.gold_plate_bg } else { p.bg_card })
                        .border_1()
                        .border_color(if starred { p.gold_bright } else { p.bronze_hairline })
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(svg_icon(
                            if starred { icons::STAR_FILLED } else { icons::STAR_OUTLINE },
                            8.5,
                            if starred { p.gold_bright } else { p.text_muted },
                        ))
                        .child(
                            div()
                                .text_size(px(9.5))
                                .text_color(if starred { p.text_ivory } else { p.text_warm })
                                .truncate()
                                .max_w(px(74.0))
                                .child(SharedString::from(label)),
                        ),
                    );
                }
                let d_rst = dispatch.clone();
                top_row = top_row.child(sk_pills).child(
                    forged_interactive(
                        "mw-drw-aug-reset",
                        HoverTone::Danger,
                        p,
                        move |_, w, cx| d_rst(MidwayAction::ResetDimStars(MidwayStarDim::Augments), w, cx),
                    )
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(2.0))
                    .bg(p.bg_card)
                    .border_1()
                    .border_color(p.bronze_hairline)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(svg_icon(icons::REFRESH, 10.0, p.text_warm)),
                );

                // Row 2: scrollable full list of archetype augments clickable for `affix_id` star
                let mut aug_row = div()
                    .id("mw-drw-aug-scroll")
                    .w_full()
                    .h(px(40.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(3.0))
                    .overflow_y_scroll();
                for (ai, (aug_id, aff, delta)) in ranked_augs.iter().enumerate() {
                    let starred = is_augment_starred(db, aug_id, starred_augs);
                    let is_core = *aff == SkillAffinity::CoreSkill;
                    let aid = aug_id.clone();
                    let d_ag = dispatch.clone();
                    let name = affix_name_by_id(lang, aug_id);
                    let delta_str = if *delta >= 0.0 {
                        format!("+{delta:.0}%")
                    } else {
                        format!("{delta:.0}%")
                    };
                    aug_row = aug_row.child(
                        forged_interactive(
                            SharedString::from(format!("mw-drw-aug-{ai}")),
                            if starred { HoverTone::Active } else { HoverTone::Standard },
                            p,
                            move |_, w, cx| d_ag(MidwayAction::ToggleAugmentStar(aid.clone()), w, cx),
                        )
                        .h(px(18.0))
                        .px(px(5.0))
                        .rounded(px(2.0))
                        .bg(if starred { p.purple_antique_bg } else { p.bg_card })
                        .border_1()
                        .border_color(if starred {
                            p.gold_bright
                        } else if is_core {
                            p.gold_plate_border
                        } else {
                            p.bronze_hairline
                        })
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .child(svg_icon(
                            if starred { icons::STAR_FILLED } else { icons::STAR_OUTLINE },
                            8.0,
                            if starred { p.gold_bright } else { p.text_muted },
                        ))
                        .child(
                            div()
                                .text_size(px(9.0))
                                .text_color(if starred { p.text_ivory } else { p.text_warm })
                                .truncate()
                                .max_w(px(108.0))
                                .child(SharedString::from(format!("{name} {delta_str}"))),
                        ),
                    );
                }
                drawer = drawer.child(top_row).child(aug_row);
            }
            MidwayDrawerTab::SkillPrio => {
                let order: Vec<String> = effective_skill_order.clone();
                let mut row = div()
                    .w_full()
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0));
                let mut seq = div().flex().items_center().gap(px(4.0));
                for (si, k) in order.iter().enumerate() {
                    if si > 0 {
                        seq = seq.child(div().text_size(px(9.5)).text_color(p.text_dim).child(">"));
                    }
                    let key_s = k.clone();
                    let d_p = dispatch.clone();
                    seq = seq.child(
                        forged_interactive(
                            SharedString::from(format!("mw-drw-skp-{si}")),
                            if skill_custom { HoverTone::Active } else { HoverTone::Standard },
                            p,
                            move |_, w, cx| d_p(MidwayAction::PromoteSkillPrio(key_s.clone()), w, cx),
                        )
                        .h(px(22.0))
                        .px(px(7.0))
                        .rounded(px(2.0))
                        .bg(if skill_custom && si == 0 {
                            p.gold_plate_bg
                        } else {
                            p.bg_card
                        })
                        .border_1()
                        .border_color(if skill_custom {
                            p.gold_plate_border
                        } else {
                            p.bronze_hairline
                        })
                        .flex()
                        .items_center()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if skill_custom { p.gold_bright } else { p.text_ivory })
                        .child(SharedString::from(format!("{}.{}", si + 1, k))),
                    );
                }
                let d_rst = dispatch.clone();
                row = row
                    .child(seq)
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(9.0))
                            .text_color(p.text_muted)
                            .truncate()
                            .child(SharedString::from(tr(lang, UiKey::MidwaySkillPromoteHint))),
                    )
                    .child(
                        forged_interactive(
                            "mw-drw-skp-reset",
                            HoverTone::Danger,
                            p,
                            move |_, w, cx| d_rst(MidwayAction::ResetDimStars(MidwayStarDim::SkillPrio), w, cx),
                        )
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(2.0))
                        .bg(p.bg_card)
                        .border_1()
                        .border_color(p.bronze_hairline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(svg_icon(icons::REFRESH, 10.0, p.text_warm)),
                    );
                drawer = drawer.child(row);
            }
            MidwayDrawerTab::Souvenirs => {
                let mut souvs: Vec<(String, f32)> = active_souv_stats(db, session)
                    .map(|m| m.iter().map(|(k, &v)| (k.clone(), v)).collect())
                    .unwrap_or_default();
                for s in session.current_arch_souvenirs() {
                    if !souvs.iter().any(|(k, _)| k == s) {
                        souvs.push((s.clone(), 0.0));
                    }
                }
                for gs in &session.midway_prefs.global_souvenirs {
                    if !souvs.iter().any(|(k, _)| k == gs) {
                        souvs.push((gs.clone(), 0.0));
                    }
                }
                souvs.sort_by(|a, b| {
                    let (aa, ag) = session.is_souvenir_starred(&a.0);
                    let (ba, bg) = session.is_souvenir_starred(&b.0);
                    (ba || bg)
                        .cmp(&(aa || ag))
                        .then_with(|| b.1.total_cmp(&a.1))
                });

                let d_rst = dispatch.clone();
                let header_row = div()
                    .w_full()
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(9.0))
                            .text_color(p.text_muted)
                            .child(SharedString::from(tr(lang, UiKey::MidwaySouvStarTip))),
                    )
                    .child(
                        forged_interactive(
                            "mw-drw-souv-reset",
                            HoverTone::Danger,
                            p,
                            move |_, w, cx| d_rst(MidwayAction::ResetDimStars(MidwayStarDim::Souvenirs), w, cx),
                        )
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(2.0))
                        .bg(p.bg_card)
                        .border_1()
                        .border_color(p.bronze_hairline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg_icon(icons::REFRESH, 9.5, p.text_warm)),
                    );

                let mut chips = div()
                    .w_full()
                    .h(px(42.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(3.0))
                    .overflow_hidden();
                for (si, (short, delta)) in souvs.iter().take(6).enumerate() {
                    let (arch_star, global_star) = session.is_souvenir_starred(short);
                    let sh_l = short.clone();
                    let sh_r = short.clone();
                    let d_l = dispatch.clone();
                    let d_r = dispatch.clone();
                    let fallback_zh = db
                        .souvenir(short)
                        .map(|s| s.zh.as_str())
                        .unwrap_or(short.as_str());
                    let fallback_en = db
                        .souvenir(short)
                        .map(|s| s.en.as_str())
                        .unwrap_or(short.as_str());
                    let label = souvenir_name(lang, short, fallback_zh, fallback_en);
                    let prefix = match (arch_star, global_star) {
                        (true, true) => "★#",
                        (true, false) => "★",
                        (false, true) => "#",
                        (false, false) => "",
                    };
                    chips = chips.child(
                        forged_interactive(
                            SharedString::from(format!("mw-drw-sv-{si}")),
                            if arch_star || global_star {
                                HoverTone::Active
                            } else {
                                HoverTone::Standard
                            },
                            p,
                            move |_, w, cx| d_l(MidwayAction::ToggleArchSouvenirStar(sh_l.clone()), w, cx),
                        )
                        .on_mouse_down(MouseButton::Right, move |_, w, cx| {
                            d_r(MidwayAction::ToggleGlobalSouvenirStar(sh_r.clone()), w, cx);
                        })
                        .h(px(19.0))
                        .px(px(5.0))
                        .rounded(px(2.0))
                        .bg(if arch_star {
                            p.gold_plate_bg
                        } else if global_star {
                            p.purple_antique_bg
                        } else {
                            p.bg_card
                        })
                        .border_1()
                        .border_color(if arch_star {
                            p.gold_bright
                        } else if global_star {
                            p.purple_arcane
                        } else {
                            p.bronze_hairline
                        })
                        .flex()
                        .items_center()
                        .text_size(px(9.0))
                        .text_color(if arch_star || global_star {
                            p.text_ivory
                        } else {
                            p.text_warm
                        })
                        .child(SharedString::from(format!("{prefix}{label} {delta:+.0}%"))),
                    );
                }
                drawer = drawer.child(header_row).child(chips);
            }
            MidwayDrawerTab::None => {}
        }
        container = container.child(drawer);
    }

    container
}

fn render_kit_card<F>(
    idx: usize,
    kit: &RecommendedKit,
    expanded: bool,
    props: &MidwayViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let db = props.midway_db;
    let session = props.session;

    let d_star = dispatch.clone();
    let d_expand = dispatch.clone();
    let kit_items = kit.kit.items.clone();

    let wr_color = if kit.kit.wr_delta >= 1.5 {
        p.gold_bright
    } else if kit.kit.wr_delta >= 0.0 {
        p.radiant_green
    } else {
        p.text_warm
    };

    // Left compact control column inside the strict 56px row: `[★]` whole-kit star + `61% ▾` expand
    let left_col = div()
        .w(px(44.0))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .child(
            forged_interactive(
                SharedString::from(format!("mw-kit-star-{idx}")),
                if kit.all_starred {
                    HoverTone::Active
                } else {
                    HoverTone::Standard
                },
                p,
                move |_, w, cx| d_star(MidwayAction::ToggleKitStar(kit_items.clone()), w, cx),
            )
            .w(px(40.0))
            .h(px(20.0))
            .rounded(px(2.0))
            .bg(if kit.all_starred {
                p.gold_plate_bg
            } else {
                p.bg_recessed
            })
            .border_1()
            .border_color(if kit.all_starred {
                p.gold_bright
            } else {
                p.bronze_hairline
            })
            .flex()
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .child(svg_icon(
                if kit.all_starred {
                    icons::STAR_FILLED
                } else {
                    icons::STAR_OUTLINE
                },
                9.5,
                if kit.all_starred {
                    p.gold_bright
                } else {
                    p.text_muted
                },
            ))
            .child(
                div()
                    .text_size(px(9.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if kit.all_starred {
                        p.gold_bright
                    } else {
                        p.text_muted
                    })
                    .child(SharedString::from(format!("#{}", idx + 1))),
            ),
        )
        .child(
            forged_interactive(
                SharedString::from(format!("mw-kit-hdr-{idx}")),
                HoverTone::CardRow,
                p,
                move |_, w, cx| d_expand(MidwayAction::ToggleExpandKit(idx), w, cx),
            )
            .w(px(40.0))
            .h(px(22.0))
            .rounded(px(2.0))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(1.0))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(wr_color)
                    .child(SharedString::from(format!("{:.0}%", kit.kit.win_rate))),
            )
            .child(svg_icon(
                if expanded {
                    icons::CHEVRON_UP
                } else {
                    icons::CHEVRON_DOWN
                },
                8.5,
                p.text_muted,
            )),
        );

    // 6-slot compact horizontal strip: `28×28` icon + `T0..T3` + `缺-XX%` + `11px` localized name
    let mut slots_row = div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex()
        .items_center()
        .gap(px(2.0));

    for (s_idx, slot) in kit.slots.iter().enumerate() {
        let iid = slot.item_id.clone();
        let d_slot = dispatch.clone();
        let is_ant = slot.category == ItemCategory::Antique;
        let thumb = render_item_thumb_square(
            props.assets,
            slot.icon_id,
            MIDWAY_KIT_ICON_PX,
            is_ant,
            slot.starred,
            slot.owned,
            p,
        );
        let slot_name = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
        let (tier_str, tier_col) = match slot.tier {
            KitTier::T0 => ("T0", p.cyan_option),
            KitTier::T1 => ("T1", p.gold_bright),
            KitTier::T2 => ("T2", p.text_warm),
            KitTier::T3 => ("T3", p.text_dim),
        };
        let drop_str = format_miss_drop(lang, slot.miss_drop);
        let drop_col = if slot.miss_drop >= 0.08 {
            p.gold_bright
        } else if slot.miss_drop >= 0.03 {
            p.text_warm
        } else {
            p.text_dim
        };

        slots_row = slots_row.child(
            forged_interactive(
                SharedString::from(format!("mw-kit-{idx}-slot-{s_idx}")),
                HoverTone::Standard,
                p,
                move |_, w, cx| d_slot(MidwayAction::ToggleItemStar(iid.clone()), w, cx),
            )
            .flex_1()
            .min_w(px(0.0))
            .h(px(52.0))
            .px(px(1.5))
            .rounded(px(2.0))
            .border_1()
            .border_color(if slot.starred {
                p.gold_plate_border
            } else {
                rgba(0x00000000).into()
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .overflow_hidden()
            // Top full-width meta row (`10px`): `T0..T3` + `缺-XX%` across full ~58px slot width (zero truncation)
            .child(
                div()
                    .w_full()
                    .h(px(10.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(1.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .text_size(px(8.0))
                            .line_height(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tier_col)
                            .flex_shrink_0()
                            .child(SharedString::from(tier_str)),
                    )
                    .child(
                        div()
                            .text_size(px(8.0))
                            .line_height(px(10.0))
                            .text_color(drop_col)
                            .flex_shrink_0()
                            .child(SharedString::from(drop_str)),
                    ),
            )
            // Middle (`28×28` icon)
            .child(thumb)
            // Bottom (`12px` row, `11px` localized item name)
            .child(
                div()
                    .w_full()
                    .h(px(12.0))
                    .text_size(px(MIDWAY_KIT_NAME_FONT_PX))
                    .line_height(px(12.0))
                    .text_center()
                    .text_color(if slot.owned {
                        p.radiant_green
                    } else if slot.starred {
                        p.text_ivory
                    } else {
                        p.text_warm
                    })
                    .truncate()
                    .child(SharedString::from(slot_name)),
            ),
        );
    }

    // Strict hard pixel lock: `54px` inner + `2px` (`border_1()`) outer card border == exact `56.0px`!
    let compact_row = div()
        .w_full()
        .h(px(MIDWAY_KIT_ROW_H_DIP - 2.0))
        .px(px(4.0))
        .py(px(1.0))
        .flex()
        .items_center()
        .gap(px(3.0))
        .overflow_hidden()
        .child(left_col)
        .child(slots_row);

    let mut card = div()
        .w_full()
        .bg(if kit.all_starred {
            rgba(0x251C36F0).into()
        } else {
            p.bg_card
        })
        .border_1()
        .border_color(if kit.all_starred {
            p.gold_plate_border
        } else if expanded {
            p.bronze_outer
        } else {
            p.bronze_hairline
        })
        .rounded(px(2.0))
        .flex()
        .flex_col()
        .child(compact_row);

    // Expanded detail drawer: 6 slots with inline collapsible craft trees + Flex swap drawer
    if expanded {
        let mut drawer = div()
            .w_full()
            .mt(px(6.0))
            .pt(px(6.0))
            .border_t_1()
            .border_color(p.bronze_hairline)
            .flex()
            .flex_col()
            .gap(px(4.0));

        for (s_idx, slot) in kit.slots.iter().enumerate() {
            let is_ant = slot.category == ItemCategory::Antique;
            let slot_name = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
            let item_exp = session.expanded_items.contains(&slot.item_id);
            let iid_star = slot.item_id.clone();
            let iid_exp = slot.item_id.clone();
            let d_s = dispatch.clone();
            let d_e = dispatch.clone();

            let cost_str = if slot.owned {
                tr(lang, UiKey::MidwayOwnedTag).to_string()
            } else if slot.craft.antique_wait_shop_roll {
                tr(lang, UiKey::MidwayAntiqueReadyTag).to_string()
            } else if session.live_match_active {
                format!("{}g", slot.craft.remaining_gold_needed)
            } else {
                format!("{}g", slot.cost)
            };

            let row = div()
                .w_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            forged_interactive(
                                SharedString::from(format!("mw-kit-{idx}-exp-{s_idx}")),
                                HoverTone::CardRow,
                                p,
                                move |_, w, cx| {
                                    d_e(MidwayAction::ToggleExpandItem(iid_exp.clone()), w, cx);
                                },
                            )
                            .flex_1()
                            .min_w(px(0.0))
                            .py(px(2.0))
                            .px(px(3.0))
                            .rounded(px(2.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(render_item_thumb(
                                props.assets,
                                slot.icon_id,
                                28.0,
                                is_ant,
                                slot.starred,
                                slot.owned,
                                p,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_size(px(10.5))
                                    .text_color(if is_ant {
                                        p.purple_arcane
                                    } else {
                                        p.text_warm
                                    })
                                    .truncate()
                                    .child(SharedString::from(slot_name)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(if slot.owned {
                                        p.radiant_green
                                    } else {
                                        p.gold_bright
                                    })
                                    .flex_shrink_0()
                                    .child(SharedString::from(cost_str)),
                            )
                            .child(svg_icon(
                                if item_exp {
                                    icons::CHEVRON_UP
                                } else {
                                    icons::CHEVRON_DOWN
                                },
                                10.0,
                                p.text_muted,
                            )),
                        )
                        .child(
                            forged_interactive(
                                SharedString::from(format!("mw-kit-{idx}-sbtn-{s_idx}")),
                                if slot.starred {
                                    HoverTone::Active
                                } else {
                                    HoverTone::Standard
                                },
                                p,
                                move |_, w, cx| {
                                    d_s(MidwayAction::ToggleItemStar(iid_star.clone()), w, cx);
                                },
                            )
                            .w(px(22.0))
                            .h(px(20.0))
                            .rounded(px(2.0))
                            .bg(p.bg_recessed)
                            .border_1()
                            .border_color(if slot.starred {
                                p.gold_bright
                            } else {
                                p.bronze_hairline
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg_icon(
                                if slot.starred {
                                    icons::STAR_FILLED
                                } else {
                                    icons::STAR_OUTLINE
                                },
                                10.0,
                                if slot.starred {
                                    p.gold_bright
                                } else {
                                    p.text_muted
                                },
                            )),
                        ),
                )
                .when(item_exp, |el| {
                    el.child(render_craft_tree_box(
                        lang,
                        db,
                        &slot.item_id,
                        &slot.craft,
                        props.assets,
                        p,
                        dispatch.clone(),
                    ))
                });

            drawer = drawer.child(row);
        }

        // Flex swap drawer
        if !kit.flex_items.is_empty() {
            let mut flex_row = div()
                .w_full()
                .mt(px(3.0))
                .pt(px(5.0))
                .border_t_1()
                .border_color(p.bronze_hairline)
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_muted)
                        .child(SharedString::from(tr(lang, UiKey::FlexDrawerLabel))),
                );
            for (f_idx, fl) in kit.flex_items.iter().enumerate() {
                let fid = fl.item_id.clone();
                let d_f = dispatch.clone();
                let fname = item_name(lang, &fl.item_id, &fl.zh, &fl.en);
                flex_row = flex_row.child(
                    forged_interactive(
                        SharedString::from(format!("mw-kit-{idx}-flex-{f_idx}")),
                        if fl.starred {
                            HoverTone::Active
                        } else {
                            HoverTone::Standard
                        },
                        p,
                        move |_, w, cx| d_f(MidwayAction::ToggleItemStar(fid.clone()), w, cx),
                    )
                    .h(px(22.0))
                    .px(px(5.0))
                    .rounded(px(2.0))
                    .bg(if fl.starred {
                        p.gold_plate_bg
                    } else {
                        p.bg_recessed
                    })
                    .border_1()
                    .border_color(if fl.starred {
                        p.gold_bright
                    } else {
                        p.bronze_hairline
                    })
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .when_some(props.assets.item_icon(fl.icon_id), |el, im| {
                        el.child(img(im).w(px(18.0)).h(px(13.0)).rounded(px(1.5)))
                    })
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(if fl.starred {
                                p.text_ivory
                            } else {
                                p.text_warm
                            })
                            .child(SharedString::from(fname)),
                    ),
                );
            }
            drawer = drawer.child(flex_row);
        }

        card = card.child(drawer);
    }

    card
}

fn render_other_row<F>(
    idx: usize,
    item: &RecommendedItem,
    props: &MidwayViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let db = props.midway_db;
    let session = props.session;
    let item_exp = session.expanded_items.contains(&item.item_id);
    let en_fallback = db
        .item(&item.item_id)
        .map(|it| it.en.as_str())
        .unwrap_or(&item.item_id);
    let name = item_name(lang, &item.item_id, &item.zh, en_fallback);
    let is_ant = item.category == ItemCategory::Antique;

    let iid_exp = item.item_id.clone();
    let iid_star = item.item_id.clone();
    let d_exp = dispatch.clone();
    let d_star = dispatch.clone();

    div()
        .w_full()
        .p(px(5.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(if item.starred {
            p.gold_plate_border
        } else {
            p.bronze_hairline
        })
        .rounded(px(2.0))
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    forged_interactive(
                        SharedString::from(format!("mw-oth-exp-{idx}")),
                        HoverTone::CardRow,
                        p,
                        move |_, w, cx| d_exp(MidwayAction::ToggleExpandItem(iid_exp.clone()), w, cx),
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(render_item_thumb(
                        props.assets,
                        item.icon_id,
                        28.0,
                        is_ant,
                        item.starred,
                        item.craft.completed,
                        p,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(10.0))
                            .text_color(if is_ant {
                                p.purple_arcane
                            } else {
                                p.text_warm
                            })
                            .truncate()
                            .child(SharedString::from(name)),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(if item.win_points >= 0.0 {
                                p.radiant_green
                            } else {
                                p.dire_red
                            })
                            .flex_shrink_0()
                            .child(SharedString::from(format!("{:+.1}%", item.win_points))),
                    )
                    .child(
                        div()
                            .text_size(px(9.5))
                            .text_color(p.text_muted)
                            .flex_shrink_0()
                            .child(SharedString::from(format!("{}g", item.cost))),
                    ),
                )
                .child(
                    forged_interactive(
                        SharedString::from(format!("mw-oth-star-{idx}")),
                        if item.starred {
                            HoverTone::Active
                        } else {
                            HoverTone::Standard
                        },
                        p,
                        move |_, w, cx| d_star(MidwayAction::ToggleItemStar(iid_star.clone()), w, cx),
                    )
                    .w(px(22.0))
                    .h(px(20.0))
                    .rounded(px(2.0))
                    .bg(p.bg_recessed)
                    .border_1()
                    .border_color(if item.starred {
                        p.gold_bright
                    } else {
                        p.bronze_hairline
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg_icon(
                        if item.starred {
                            icons::STAR_FILLED
                        } else {
                            icons::STAR_OUTLINE
                        },
                        10.0,
                        if item.starred {
                            p.gold_bright
                        } else {
                            p.text_muted
                        },
                    )),
                ),
        )
        .when(item_exp, |el| {
            el.child(render_craft_tree_box(
                lang,
                db,
                &item.item_id,
                &item.craft,
                props.assets,
                p,
                dispatch.clone(),
            ))
        })
}

/// Render the full Mode 2 Midway body (scrollable) plus optional 31-hero 6-column picker modal.
pub fn render_midway_body<F>(
    props: &MidwayViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let session = props.session;
    let db = props.midway_db;

    let hero_id = resolve_hero_id(props.hero_db, &session.hero_npc);
    let h_name = hero_display_name(lang, db, &session.hero_npc);

    let d_picker = dispatch.clone();
    let d_back = dispatch.clone();

    // 1. Hero header bar
    let show_back =
        session.phase == GamePhase::HeroSelection && session.manual_hero_preview && !session.hero_pick_recs.is_empty();

    let mut hero_bar = div()
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .bg(p.bg_elevated)
        .border_b_1()
        .border_color(p.bronze_hairline)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            forged_interactive(
                "mw-hero-selector",
                HoverTone::Standard,
                p,
                move |_, w, cx| d_picker(MidwayAction::OpenHeroPicker, w, cx),
            )
            .h(px(30.0))
            .px(px(6.0))
            .rounded(px(2.0))
            .bg(p.bg_recessed)
            .border_1()
            .border_color(p.bronze_inner)
            .flex()
            .items_center()
            .gap(px(6.0))
            .when_some(
                hero_id.and_then(|id| props.assets.hero_portrait(id)),
                |el, im| {
                    el.child(
                        img(im)
                            .w(px(34.0))
                            .h(px(20.0))
                            .rounded(px(1.5))
                            .flex_shrink_0(),
                    )
                },
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .font_family(FONT_SERIF)
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text_ivory)
                    .child(SharedString::from(h_name)),
            )
            .child(svg_icon(icons::CHEVRON_DOWN, 11.0, p.gold_plate_border)),
        );

    let mut right_pills = div().flex().items_center().gap(px(5.0)).flex_shrink_0();
    if show_back {
        right_pills = right_pills.child(
            forged_interactive(
                "mw-back-picks",
                HoverTone::Standard,
                p,
                move |_, w, cx| d_back(MidwayAction::BackToHeroPicks, w, cx),
            )
            .h(px(22.0))
            .px(px(6.0))
            .rounded(px(2.0))
            .bg(p.bg_recessed)
            .border_1()
            .border_color(p.bronze_hairline)
            .flex()
            .items_center()
            .gap(px(3.0))
            .text_size(px(9.5))
            .text_color(p.cyan_option)
            .child(svg_icon(icons::ARROW_LEFT, 10.0, p.cyan_option))
            .child(SharedString::from(tr(lang, UiKey::MidwayBackToPicks))),
        );
    }
    if session.round_confirmed || session.live_match_active {
        right_pills = right_pills.child(
            div()
                .h(px(22.0))
                .px(px(6.0))
                .rounded(px(2.0))
                .bg(p.bg_recessed)
                .border_1()
                .border_color(p.bronze_hairline)
                .flex()
                .items_center()
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_ivory)
                .child(SharedString::from(format!("R{}", session.round))),
        );
    }
    if session.live_match_active {
        right_pills = right_pills.child(
            div()
                .h(px(22.0))
                .px(px(6.0))
                .rounded(px(2.0))
                .bg(p.gold_soft_fill)
                .border_1()
                .border_color(p.gold_plate_border)
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(svg_icon(icons::COIN_STACK, 11.0, p.gold_bright))
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.gold_bright)
                        .child(SharedString::from(format!("{}g", session.gold))),
                ),
        );
    }
    hero_bar = hero_bar.child(right_pills);

    // Main scrollable body
    let mut scroll_col = div()
        .id("mw-scroll-body")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .px(px(10.0))
        .py(px(7.0))
        .flex()
        .flex_col()
        .gap(px(7.0))
        .font_family(FONT_SANS);

    // Hero Selection view if active & not manually previewing
    let in_hero_pick_view = session.phase == GamePhase::HeroSelection
        && !session.manual_hero_preview
        && !session.hero_pick_recs.is_empty();

    if in_hero_pick_view {
        scroll_col = scroll_col.child(section_eyebrow(tr(lang, UiKey::HeroRecsTitle), p));
        for (i, rec) in session.hero_pick_recs.iter().enumerate() {
            let npc = rec.hero_npc.clone();
            let npc_star = rec.hero_npc.clone();
            let d_sel = dispatch.clone();
            let d_hstar = dispatch.clone();
            let r_name = hero_display_name(lang, db, &rec.hero_npc);
            let h_starred = rec.starred || session.is_hero_starred(&rec.hero_npc);
            scroll_col = scroll_col.child(
                div()
                    .w_full()
                    .p(px(6.0))
                    .bg(p.bg_card)
                    .border_1()
                    .border_color(if h_starred || i == 0 {
                        p.gold_plate_border
                    } else {
                        p.bronze_hairline
                    })
                    .rounded(px(2.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        forged_interactive(
                            SharedString::from(format!("mw-pick-rec-{i}")),
                            HoverTone::CardRow,
                            p,
                            move |_, w, cx| d_sel(MidwayAction::SelectHero(npc.clone()), w, cx),
                        )
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w(px(0.0))
                                .when_some(
                                    props.assets.hero_portrait(if rec.hero_id != 0 {
                                        rec.hero_id
                                    } else {
                                        resolve_hero_id(props.hero_db, &rec.hero_npc).unwrap_or(0)
                                    }),
                                    |el, im| {
                                        el.child(img(im).w(px(44.0)).h(px(25.0)).rounded(px(2.0)))
                                    },
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text_ivory)
                                        .truncate()
                                        .child(SharedString::from(r_name)),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if rec.win_delta >= 0.0 {
                                    p.gold_bright
                                } else {
                                    p.text_muted
                                })
                                .child(SharedString::from(format!("{:+.1}%", rec.win_delta))),
                        ),
                    )
                    .child(
                        forged_interactive(
                            SharedString::from(format!("mw-pick-star-{i}")),
                            if h_starred { HoverTone::Active } else { HoverTone::Standard },
                            p,
                            move |_, w, cx| d_hstar(MidwayAction::ToggleHeroStar(npc_star.clone()), w, cx),
                        )
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(2.0))
                        .bg(p.bg_recessed)
                        .border_1()
                        .border_color(if h_starred { p.gold_bright } else { p.bronze_hairline })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg_icon(
                            if h_starred { icons::STAR_FILLED } else { icons::STAR_OUTLINE },
                            10.0,
                            if h_starred { p.gold_bright } else { p.text_muted },
                        )),
                    ),
            );
        }
    } else {
        // 2. Archetype capsule strip (`28px` height, per-capsule `*` default star + `[↺]` when bucket has stars)
        if !session.visible_archetypes.is_empty() {
            let mut caps_wrap = div().w_full().flex().flex_wrap().items_center().gap(px(4.0));
            for (i, cap) in session.visible_archetypes.iter().enumerate() {
                let active = cap.id == session.selected_archetype_id;
                let aid = cap.id.clone();
                let aid_star = cap.id.clone();
                let d_a = dispatch.clone();
                let d_as = dispatch.clone();
                let label = archetype_name(lang, &cap.id, &cap.name_zh);
                let (bg, border, fg) = if cap.is_aghanim {
                    if active {
                        (p.aghanim_blue_bg, p.gold_bright, p.text_ivory)
                    } else {
                        (p.aghanim_blue_bg, p.aghanim_blue_border, p.text_warm)
                    }
                } else if cap.is_neutral {
                    if active {
                        (p.purple_antique_bg, p.gold_bright, p.text_ivory)
                    } else {
                        (p.purple_antique_bg, p.purple_antique_border, p.text_warm)
                    }
                } else if active {
                    (p.gold_plate_bg, p.gold_bright, p.text_ivory)
                } else {
                    (p.bg_card, p.bronze_hairline, p.text_muted)
                };

                caps_wrap = caps_wrap.child(
                    div()
                        .h(px(MIDWAY_ARCH_CAPSULE_H_DIP))
                        .rounded(px(2.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .child(
                            forged_interactive(
                                SharedString::from(format!("mw-arch-star-{i}")),
                                if cap.is_starred_default {
                                    HoverTone::Active
                                } else {
                                    HoverTone::Standard
                                },
                                p,
                                move |_, w, cx| d_as(MidwayAction::ToggleArchetypeStar(aid_star.clone()), w, cx),
                            )
                            .w(px(20.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg_icon(
                                if cap.is_starred_default {
                                    icons::STAR_FILLED
                                } else {
                                    icons::STAR_OUTLINE
                                },
                                9.5,
                                if cap.is_starred_default {
                                    p.gold_bright
                                } else {
                                    p.text_dim
                                },
                            )),
                        )
                        .child(
                            forged_interactive(
                                SharedString::from(format!("mw-arch-{i}")),
                                if active {
                                    HoverTone::Active
                                } else {
                                    HoverTone::Standard
                                },
                                p,
                                move |_, w, cx| d_a(MidwayAction::SelectArchetype(aid.clone()), w, cx),
                            )
                            .h_full()
                            .pr(px(7.0))
                            .pl(px(2.0))
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(if active {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(fg)
                                    .child(SharedString::from(label)),
                            )
                            .child(
                                div()
                                    .text_size(px(9.5))
                                    .text_color(if active { p.gold_bright } else { p.text_dim })
                                    .child(SharedString::from(format!("{:.1}%", cap.win_rate))),
                            ),
                        ),
                );
            }
            if session.current_bucket_has_any_stars() {
                let d_reset_arch = dispatch.clone();
                caps_wrap = caps_wrap.child(
                    forged_interactive(
                        "mw-arch-bucket-reset",
                        HoverTone::Danger,
                        p,
                        move |_, w, cx| d_reset_arch(MidwayAction::ResetArchStars, w, cx),
                    )
                    .w(px(26.0))
                    .h(px(MIDWAY_ARCH_CAPSULE_H_DIP))
                    .rounded(px(2.0))
                    .bg(p.bg_recessed)
                    .border_1()
                    .border_color(p.bronze_hairline)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg_icon(icons::REFRESH, 11.0, p.text_warm)),
                );
            }
            scroll_col = scroll_col.child(caps_wrap);
        }

        // 3. Switch hint banner (if active)
        if let Some(ref hint) = session.switch_hint {
            let d_acc = dispatch.clone();
            let d_dis = dispatch.clone();
            let target_name = archetype_name(lang, &hint.archetype_id, &hint.name_zh);
            scroll_col = scroll_col.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(2.0))
                    .bg(p.aghanim_blue_bg)
                    .border_1()
                    .border_color(p.aghanim_blue_border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        forged_interactive(
                            "mw-switch-accept",
                            HoverTone::Accent,
                            p,
                            move |_, w, cx| d_acc(MidwayAction::AcceptSwitchHint, w, cx),
                        )
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_ivory)
                        .child(SharedString::from(format!(
                            "{} {} ({:.1}%)",
                            tr(lang, UiKey::SwitchHintPrefix),
                            target_name,
                            hint.win_rate
                        ))),
                    )
                    .child(
                        forged_interactive(
                            "mw-switch-dismiss",
                            HoverTone::Danger,
                            p,
                            move |_, w, cx| d_dis(MidwayAction::DismissSwitchHint, w, cx),
                        )
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(2.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(svg_icon(icons::CLOSE, 10.0, p.text_warm)),
                    ),
            );
        }

        // 4. Playstyle guide well
        let active_role_key = session
            .visible_archetypes
            .iter()
            .find(|c| c.id == session.selected_archetype_id)
            .map(|c| c.role_archetype.key())
            .unwrap_or("physical");
        let guide_str = archetype_guide(
            lang,
            &session.selected_archetype_id,
            session.active_guide_zh(db),
            active_role_key,
        );
        if !guide_str.trim().is_empty() {
            scroll_col = scroll_col.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(2.0))
                    .bg(p.bg_recessed)
                    .border_l_2()
                    .border_color(p.gold_plate_border)
                    .text_size(px(10.0))
                    .text_color(p.text_warm)
                    .child(SharedString::from(guide_str)),
            );
        }

        // 5. v0.5 26px 3-in-1 Micro-Bar + on-demand `<= 76px` mutex drawer (Augments / SkillPrio / Souvenirs)
        scroll_col = scroll_col.child(render_three_in_one_micro_bar(props, p, dispatch.clone()));

        // 6. Held visitor custody pills (Ditto)
        for held in &session.held_visitor_items {
            let msg = format!(
                "{} (R{})",
                format_visitor_custody(lang, &held.item_id),
                held.expire_round
            );
            scroll_col = scroll_col.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(2.0))
                    .bg(p.purple_antique_bg)
                    .border_1()
                    .border_color(p.purple_antique_border)
                    .text_size(px(10.0))
                    .text_color(p.text_ivory)
                    .child(SharedString::from(msg)),
            );
        }

        // 7. Empty Star Warning banner
        if session.starred_count() == 0 {
            scroll_col = scroll_col.child(
                div()
                    .w_full()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(2.0))
                    .bg(p.gold_soft_fill)
                    .border_1()
                    .border_color(p.gold_plate_border)
                    .text_size(px(10.0))
                    .text_color(p.gold_bright)
                    .child(SharedString::from(tr(lang, UiKey::EmptyStarBanner))),
            );
        }

        // 8. Complete 6-Slot Kits (1..=8 sets — 100% preserved!)
        scroll_col = scroll_col.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .child(section_eyebrow(tr(lang, UiKey::KitsSectionTitle), p)),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.5))
                        .rounded(px(2.0))
                        .bg(p.bg_recessed)
                        .border_1()
                        .border_color(p.bronze_hairline)
                        .text_size(px(9.5))
                        .text_color(p.gold_bright)
                        .child(SharedString::from(format!(
                            "{} {}",
                            tr(lang, UiKey::LockedCountPrefix),
                            session.starred_count()
                        ))),
                ),
        );

        if session.board.kits.is_empty() {
            scroll_col = scroll_col.child(
                div()
                    .w_full()
                    .p(px(10.0))
                    .bg(p.bg_recessed)
                    .border_1()
                    .border_color(p.bronze_hairline)
                    .text_size(px(10.5))
                    .text_color(p.text_muted)
                    .child(SharedString::from(tr(lang, UiKey::MidwayNoKitsHint))),
            );
        } else {
            for (k_idx, kit) in session.board.kits.iter().enumerate() {
                let is_exp = session.expanded_kit_idx == Some(k_idx);
                scroll_col = scroll_col.child(render_kit_card(
                    k_idx,
                    kit,
                    is_exp,
                    props,
                    p,
                    dispatch.clone(),
                ));
            }
        }

        // 9. Collapsible Other Pool (5 category tabs; standalone transitions removed in v0.5)
        let d_other = dispatch.clone();
        scroll_col = scroll_col.child(
            forged_interactive(
                "mw-other-toggle",
                HoverTone::CardRow,
                p,
                move |_, w, cx| d_other(MidwayAction::ToggleShowOther, w, cx),
            )
            .w_full()
            .h(px(26.0))
            .px(px(8.0))
            .rounded(px(2.0))
            .bg(p.bg_elevated)
            .border_1()
            .border_color(p.bronze_hairline)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(10.5))
                    .font_family(FONT_SERIF)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_ivory)
                    .child(SharedString::from(format!(
                        "{} ({})",
                        tr(lang, UiKey::OtherPoolTitle),
                        session.board.other.len()
                    ))),
            )
            .child(svg_icon(
                if session.show_other {
                    icons::CHEVRON_UP
                } else {
                    icons::CHEVRON_DOWN
                },
                11.0,
                p.text_muted,
            )),
        );

        if session.show_other {
            let mut cat_bar = div().w_full().flex().items_center().gap(px(4.0));
            for cat in OtherCategory::ALL {
                let active = session.other_category == cat;
                let d_cat = dispatch.clone();
                cat_bar = cat_bar.child(
                    forged_interactive(
                        SharedString::from(format!("mw-cat-{cat:?}")),
                        if active {
                            HoverTone::Active
                        } else {
                            HoverTone::Standard
                        },
                        p,
                        move |_, w, cx| d_cat(MidwayAction::SelectOtherCategory(cat), w, cx),
                    )
                    .flex_1()
                    .h(px(22.0))
                    .rounded(px(2.0))
                    .bg(if active {
                        p.gold_plate_bg
                    } else {
                        p.bg_recessed
                    })
                    .border_1()
                    .border_color(if active {
                        p.gold_plate_border
                    } else {
                        p.bronze_hairline
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.8))
                    .text_color(if active { p.text_ivory } else { p.text_muted })
                    .child(SharedString::from(cat.label(lang))),
                );
            }
            scroll_col = scroll_col.child(cat_bar);

            let filtered: Vec<&RecommendedItem> = session
                .board
                .other
                .iter()
                .filter(|it| {
                    db.item(&it.item_id)
                        .map(|raw| item_matches_other_category(db, raw, session.other_category))
                        .unwrap_or(false)
                })
                .collect();

            for (o_idx, item) in filtered.into_iter().enumerate() {
                scroll_col =
                    scroll_col.child(render_other_row(o_idx, item, props, p, dispatch.clone()));
            }
        }
    }

    let mut root = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .child(hero_bar)
        .child(scroll_col);

    // 11. 31-Hero 6-Column IME Picker Modal
    if props.hero_picker_open {
        let d_bg = dispatch.clone();
        let d_x = dispatch.clone();
        let mut matches = search_midway_heroes(db, props.hero_query);
        // §2.2 ⑤ Pin starred heroes to top of the 31-hero 6-column picker modal
        matches.sort_by(|a, b| {
            let sa = session.is_hero_starred(&a.npc);
            let sb = session.is_hero_starred(&b.npc);
            sb.cmp(&sa)
        });

        let mut grid = div()
            .id("mw-hero-grid")
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0));

        for chunk in matches.chunks(6) {
            let mut row = div().w_full().flex().items_center().gap(px(4.0));
            for h in chunk {
                let npc = h.npc.clone();
                let npc_star = h.npc.clone();
                let d_h = dispatch.clone();
                let d_hs = dispatch.clone();
                let hid = resolve_hero_id(props.hero_db, &h.npc);
                let h_label = hero_name(lang, &h.npc, &h.zh, &h.en);
                let selected = h.npc == session.hero_npc;
                let h_starred = session.is_hero_starred(&h.npc);
                row = row.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(
                            forged_interactive(
                                SharedString::from(format!("mw-hp-{}", h.short)),
                                if selected {
                                    HoverTone::Active
                                } else {
                                    HoverTone::Standard
                                },
                                p,
                                move |_, w, cx| d_h(MidwayAction::SelectHero(npc.clone()), w, cx),
                            )
                            .w_full()
                            .p(px(3.0))
                            .rounded(px(2.0))
                            .bg(if selected {
                                p.gold_plate_bg
                            } else {
                                p.bg_card
                            })
                            .border_1()
                            .border_color(if selected || h_starred {
                                p.gold_bright
                            } else {
                                p.bronze_hairline
                            })
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.0))
                            .when_some(
                                hid.and_then(|id| props.assets.hero_portrait(id)),
                                |el, im| el.child(img(im).w(px(52.0)).h(px(30.0)).rounded(px(1.5))),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(8.8))
                                    .text_color(if selected { p.text_ivory } else { p.text_warm })
                                    .truncate()
                                    .child(SharedString::from(h_label)),
                            ),
                        )
                        .child(
                            forged_interactive(
                                SharedString::from(format!("mw-hp-star-{}", h.short)),
                                if h_starred { HoverTone::Active } else { HoverTone::Standard },
                                p,
                                move |_, w, cx| d_hs(MidwayAction::ToggleHeroStar(npc_star.clone()), w, cx),
                            )
                            .absolute()
                            .top(px(2.0))
                            .right(px(2.0))
                            .w(px(14.0))
                            .h(px(14.0))
                            .rounded(px(2.0))
                            .bg(rgba(0x100B18D8))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg_icon(
                                if h_starred { icons::STAR_FILLED } else { icons::STAR_OUTLINE },
                                9.0,
                                if h_starred { p.gold_bright } else { p.text_muted },
                            )),
                        ),
                );
            }
            // Pad incomplete final row to keep 6 equal columns
            for _ in chunk.len()..6 {
                row = row.child(div().flex_1());
            }
            grid = grid.child(row);
        }

        root = root.child(
            div()
                .id("mw-hero-picker-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x06040AB8))
                .p(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    d_bg(MidwayAction::CloseHeroPicker, w, cx);
                })
                .child(
                    div()
                        .w_full()
                        .h(px(420.0))
                        .bg(p.bg_popover)
                        .border_2()
                        .border_color(p.bronze_outer)
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_family(FONT_SERIF)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.text_ivory)
                                        .child(SharedString::from(tr(
                                            lang,
                                            UiKey::MidwaySelectHeroLabel,
                                        ))),
                                )
                                .child(
                                    forged_interactive(
                                        "mw-hp-close",
                                        HoverTone::Danger,
                                        p,
                                        move |_, w, cx| {
                                            d_x(MidwayAction::CloseHeroPicker, w, cx);
                                        },
                                    )
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(2.0))
                                    .bg(p.bg_recessed)
                                    .border_1()
                                    .border_color(p.bronze_hairline)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(svg_icon(icons::CLOSE, 10.0, p.text_warm)),
                                ),
                        )
                        // Native gpui-component IME search input
                        .child(
                            div()
                                .w_full()
                                .h(px(30.0))
                                .px(px(6.0))
                                .bg(p.bg_recessed)
                                .border_1()
                                .border_color(p.gold_plate_border)
                                .rounded(px(2.0))
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(svg_icon(icons::SEARCH, 12.0, p.gold_plate_border))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .child(
                                            Input::new(props.hero_search_input)
                                                .appearance(false)
                                                .cleanable(true),
                                        ),
                                ),
                        )
                        .child(grid),
                ),
        );
    }

    root.into_any_element()
}
