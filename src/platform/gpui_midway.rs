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
    affix_name_by_id, archetype_guide, archetype_name, format_visitor_custody, hero_name,
    item_name, skill_target_display_name, tr, Language, UiKey,
};
use crate::core::midway::data::{ItemCategory, MidwayDb, SkillAffinity};
use crate::core::midway::recipe::{CraftNode, CraftTree};
use crate::core::midway::recommend::{
    item_matches_other_category, OtherCategory, RecommendedItem, RecommendedKit,
    RecommendedTransitionItem,
};
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::HeroDb;
use crate::core::ui_nav::HoverTone;
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_theme::{
    forged_interactive, icons, section_eyebrow, svg_icon, ForgedPalette, FONT_SANS, FONT_SERIF,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidwayAction {
    OpenHeroPicker,
    CloseHeroPicker,
    SelectHero(String),
    BackToHeroPicks,
    SelectArchetype(String),
    AcceptSwitchHint,
    DismissSwitchHint,
    ToggleCoreAugments,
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
    pub core_augments_expanded: bool,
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

fn render_core_augments_strip<F>(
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
    let profile = &session.board.core_skill_profile;

    // Collect & classify augments for the active archetype
    let mut ranked: Vec<(String, SkillAffinity, f32)> = Vec::new();
    if let Some(aug_map) = active_aug_stats(db, session) {
        for (aug_id, &delta) in aug_map {
            if delta <= 0.1 {
                continue;
            }
            let (aff, _) = db.classify_affix_affinity(
                &session.hero_npc,
                &session.selected_archetype_id,
                profile,
                aug_id,
            );
            if matches!(aff, SkillAffinity::CoreSkill | SkillAffinity::SupportSkill) {
                ranked.push((aug_id.clone(), aff, delta));
            }
        }
    }
    ranked.sort_by(|a, b| {
        let tier_a = if a.1 == SkillAffinity::CoreSkill { 0 } else { 1 };
        let tier_b = if b.1 == SkillAffinity::CoreSkill { 0 } else { 1 };
        tier_a
            .cmp(&tier_b)
            .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
    });

    let d_toggle = dispatch.clone();
    let expanded = props.core_augments_expanded;

    let top3_chips: Vec<Div> = ranked
        .iter()
        .take(3)
        .map(|(aug_id, aff, delta)| {
            let label = affix_name_by_id(lang, aug_id);
            let is_core = *aff == SkillAffinity::CoreSkill;
            div()
                .px(px(4.0))
                .py(px(1.0))
                .rounded(px(2.0))
                .bg(if is_core {
                    p.gold_soft_fill
                } else {
                    p.bg_recessed
                })
                .border_1()
                .border_color(if is_core {
                    p.gold_plate_border
                } else {
                    p.bronze_hairline
                })
                .text_size(px(9.5))
                .text_color(if is_core {
                    p.gold_bright
                } else {
                    p.text_warm
                })
                .truncate()
                .max_w(px(110.0))
                .child(SharedString::from(format!("{label} +{delta:.1}%")))
        })
        .collect();

    let header = forged_interactive(
        "mw-core-aug-toggle",
        HoverTone::CardRow,
        p,
        move |_, w, cx| d_toggle(MidwayAction::ToggleCoreAugments, w, cx),
    )
    .w_full()
    .h(px(26.0))
    .px(px(7.0))
    .rounded(px(2.0))
    .bg(p.bg_elevated)
    .border_1()
    .border_color(if expanded {
        p.gold_plate_border
    } else {
        p.bronze_hairline
    })
    .flex()
    .items_center()
    .justify_between()
    .gap(px(5.0))
    .child(
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .flex_shrink_0()
            .child(svg_icon(icons::AUGMENT_GEAR, 11.0, p.gold_bright))
            .child(
                div()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_ivory)
                    .child(SharedString::from(tr(
                        lang,
                        UiKey::MidwayCoreAugmentsTitle,
                    ))),
            ),
    )
    .child(
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .overflow_hidden()
            .children(top3_chips),
    )
    .child(svg_icon(
        if expanded {
            icons::CHEVRON_UP
        } else {
            icons::CHEVRON_DOWN
        },
        11.0,
        p.text_muted,
    ));

    let mut container = div().w_full().flex().flex_col().gap(px(4.0)).child(header);

    if expanded {
        let mut detail = div()
            .w_full()
            .p(px(7.0))
            .bg(p.bg_recessed)
            .border_1()
            .border_color(p.bronze_hairline)
            .rounded(px(2.0))
            .flex()
            .flex_col()
            .gap(px(5.0));

        // Core / Support skill tags if available (10-language localized display names, zero raw IDs)
        let core_labels: Vec<String> = profile
            .core_skills
            .iter()
            .take(3)
            .map(|(sk, _)| skill_target_display_name(lang, db, sk))
            .filter(|s| !s.is_empty())
            .collect();
        let support_labels: Vec<String> = profile
            .support_skills
            .iter()
            .take(2)
            .map(|sk| skill_target_display_name(lang, db, sk))
            .filter(|s| !s.is_empty())
            .collect();
        if !core_labels.is_empty() || !support_labels.is_empty() {
            let mut skill_row = div().flex().flex_wrap().gap(px(4.0));
            for sk_name in &core_labels {
                skill_row = skill_row.child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(2.0))
                        .bg(p.gold_plate_bg)
                        .border_1()
                        .border_color(p.gold_plate_border)
                        .text_size(px(9.5))
                        .text_color(p.text_ivory)
                        .child(SharedString::from(format!(
                            "{}: {}",
                            tr(lang, UiKey::MidwayCoreSkillTag),
                            sk_name
                        ))),
                );
            }
            for sk_name in &support_labels {
                skill_row = skill_row.child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(2.0))
                        .bg(p.bg_card)
                        .border_1()
                        .border_color(p.bronze_hairline)
                        .text_size(px(9.5))
                        .text_color(p.text_muted)
                        .child(SharedString::from(format!(
                            "{}: {}",
                            tr(lang, UiKey::MidwaySupportSkillTag),
                            sk_name
                        ))),
                );
            }
            detail = detail.child(skill_row);
        }

        // Top 8 augments grid (2 columns)
        let mut aug_grid = div().flex().flex_col().gap(px(3.0));
        for chunk in ranked.iter().take(8).collect::<Vec<_>>().chunks(2) {
            let mut r = div().flex().items_center().gap(px(4.0));
            for (aug_id, aff, delta) in chunk {
                let is_core = *aff == SkillAffinity::CoreSkill;
                let name = affix_name_by_id(lang, aug_id);
                r = r.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(2.0))
                        .bg(p.bg_card)
                        .border_1()
                        .border_color(if is_core {
                            p.gold_plate_border
                        } else {
                            p.bronze_hairline
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(if is_core {
                                    p.text_ivory
                                } else {
                                    p.text_warm
                                })
                                .truncate()
                                .child(SharedString::from(name)),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_core {
                                    p.gold_bright
                                } else {
                                    p.radiant_green
                                })
                                .flex_shrink_0()
                                .child(SharedString::from(format!("+{delta:.1}%"))),
                        ),
                );
            }
            aug_grid = aug_grid.child(r);
        }
        detail = detail.child(aug_grid);
        container = container.child(detail);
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

    let star_btn = forged_interactive(
        SharedString::from(format!("mw-kit-star-{idx}")),
        if kit.all_starred {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_star(MidwayAction::ToggleKitStar(kit_items.clone()), w, cx),
    )
    .h(px(20.0))
    .px(px(6.0))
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
    .gap(px(3.0))
    .text_size(px(9.5))
    .font_weight(FontWeight::SEMIBOLD)
    .text_color(if kit.all_starred {
        p.gold_bright
    } else {
        p.text_warm
    })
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
    .child(SharedString::from(tr(
        lang,
        if kit.all_starred {
            UiKey::UnstarWholeKit
        } else {
            UiKey::StarWholeKit
        },
    )));

    let wr_color = if kit.kit.wr_delta >= 1.5 {
        p.gold_bright
    } else if kit.kit.wr_delta >= 0.0 {
        p.radiant_green
    } else {
        p.text_warm
    };

    // Header row
    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            forged_interactive(
                SharedString::from(format!("mw-kit-hdr-{idx}")),
                HoverTone::CardRow,
                p,
                move |_, w, cx| d_expand(MidwayAction::ToggleExpandKit(idx), w, cx),
            )
            .flex_1()
            .min_w(px(0.0))
            .py(px(2.0))
            .rounded(px(2.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .px(px(4.0))
                    .py(px(1.0))
                    .rounded(px(2.0))
                    .bg(p.bg_recessed)
                    .border_1()
                    .border_color(p.bronze_hairline)
                    .text_size(px(9.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.text_ivory)
                    .child(SharedString::from(format!("#{}", idx + 1))),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(wr_color)
                    .child(SharedString::from(format!(
                        "{} {:.1}%",
                        tr(lang, UiKey::KitFullWrPrefix),
                        kit.kit.win_rate
                    ))),
            )
            .child(
                div()
                    .text_size(px(9.5))
                    .text_color(p.text_muted)
                    .child(SharedString::from(format!(
                        "{} {:.0}%",
                        tr(lang, UiKey::KitPickPrefix),
                        kit.kit.pick_pct
                    ))),
            )
            .child(svg_icon(
                if expanded {
                    icons::CHEVRON_UP
                } else {
                    icons::CHEVRON_DOWN
                },
                10.0,
                p.text_muted,
            )),
        )
        .child(star_btn);

    // 6-slot compact icon row (click any slot to toggle its individual star)
    let mut icons_row = div().w_full().flex().items_center().gap(px(5.0)).mt(px(5.0));
    for (s_idx, slot) in kit.slots.iter().enumerate() {
        let iid = slot.item_id.clone();
        let d_slot = dispatch.clone();
        let is_ant = slot.category == ItemCategory::Antique;
        let thumb = render_item_thumb(
            props.assets,
            slot.icon_id,
            56.0,
            is_ant,
            slot.starred,
            slot.owned,
            p,
        );
        let slot_name = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
        icons_row = icons_row.child(
            forged_interactive(
                SharedString::from(format!("mw-kit-{idx}-slot-{s_idx}")),
                HoverTone::Standard,
                p,
                move |_, w, cx| d_slot(MidwayAction::ToggleItemStar(iid.clone()), w, cx),
            )
            .flex_1()
            .min_w(px(0.0))
            .p(px(2.0))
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
            .gap(px(2.0))
            .child(thumb)
            .child(
                div()
                    .w_full()
                    .text_size(px(8.8))
                    .text_color(if slot.owned {
                        p.radiant_green
                    } else if slot.starred {
                        p.text_ivory
                    } else {
                        p.text_muted
                    })
                    .truncate()
                    .child(SharedString::from(slot_name)),
            ),
        );
    }

    let mut card = div()
        .w_full()
        .p(px(7.0))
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
        .child(header)
        .child(icons_row);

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

fn render_transition_row<F>(
    idx: usize,
    tr_item: &RecommendedTransitionItem,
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
    let item_id = &tr_item.transition.item_id;
    let item_exp = session.expanded_items.contains(item_id);
    let name = item_name(lang, item_id, &tr_item.zh, &tr_item.en);
    let is_ant = tr_item.category == ItemCategory::Antique;

    let iid_exp = item_id.clone();
    let iid_star = item_id.clone();
    let d_exp = dispatch.clone();
    let d_star = dispatch.clone();

    let cost_str = if tr_item.owned {
        tr(lang, UiKey::MidwayOwnedTag).to_string()
    } else if session.live_match_active {
        format!("{}g", tr_item.craft.remaining_gold_needed)
    } else {
        format!("{}g", tr_item.cost)
    };

    div()
        .w_full()
        .p(px(5.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(if tr_item.starred {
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
                        SharedString::from(format!("mw-tr-exp-{idx}")),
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
                        tr_item.icon_id,
                        32.0,
                        is_ant,
                        tr_item.starred,
                        tr_item.owned,
                        p,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(10.5))
                            .text_color(p.text_warm)
                            .truncate()
                            .child(SharedString::from(name)),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.radiant_green)
                            .flex_shrink_0()
                            .child(SharedString::from(format!(
                                "+{:.1}%",
                                tr_item.transition.delta_pct
                            ))),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(if tr_item.owned {
                                p.radiant_green
                            } else {
                                p.gold_bright
                            })
                            .flex_shrink_0()
                            .child(SharedString::from(cost_str)),
                    ),
                )
                .child(
                    forged_interactive(
                        SharedString::from(format!("mw-tr-star-{idx}")),
                        if tr_item.starred {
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
                    .border_color(if tr_item.starred {
                        p.gold_bright
                    } else {
                        p.bronze_hairline
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg_icon(
                        if tr_item.starred {
                            icons::STAR_FILLED
                        } else {
                            icons::STAR_OUTLINE
                        },
                        10.0,
                        if tr_item.starred {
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
                item_id,
                &tr_item.craft,
                props.assets,
                p,
                dispatch.clone(),
            ))
        })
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
            let d_sel = dispatch.clone();
            let r_name = hero_display_name(lang, db, &rec.hero_npc);
            scroll_col = scroll_col.child(
                forged_interactive(
                    SharedString::from(format!("mw-pick-rec-{i}")),
                    HoverTone::CardRow,
                    p,
                    move |_, w, cx| d_sel(MidwayAction::SelectHero(npc.clone()), w, cx),
                )
                .w_full()
                .p(px(7.0))
                .bg(p.bg_card)
                .border_1()
                .border_color(if i == 0 {
                    p.gold_plate_border
                } else {
                    p.bronze_hairline
                })
                .rounded(px(2.0))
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
                        .when_some(props.assets.hero_portrait(rec.hero_id), |el, im| {
                            el.child(img(im).w(px(44.0)).h(px(25.0)).rounded(px(2.0)))
                        })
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
            );
        }
    } else {
        // 2. Archetype capsule strip (wraps cleanly up to 2 rows)
        if !session.visible_archetypes.is_empty() {
            let mut caps_wrap = div().w_full().flex().flex_wrap().gap(px(4.0));
            for (i, cap) in session.visible_archetypes.iter().enumerate() {
                let active = cap.id == session.selected_archetype_id;
                let aid = cap.id.clone();
                let d_a = dispatch.clone();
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
                    .h(px(24.0))
                    .px(px(7.0))
                    .rounded(px(2.0))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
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

        // 5. NEW V2b 26px Collapsible Core Augments Micro-Bar
        scroll_col = scroll_col.child(render_core_augments_strip(props, p, dispatch.clone()));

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

        // 9. Transitions section
        if !session.board.transitions.is_empty() {
            scroll_col = scroll_col.child(section_eyebrow(tr(lang, UiKey::TransitionsTitle), p));
            for (t_idx, tr_item) in session.board.transitions.iter().enumerate() {
                scroll_col = scroll_col.child(render_transition_row(
                    t_idx,
                    tr_item,
                    props,
                    p,
                    dispatch.clone(),
                ));
            }
        }

        // 10. Collapsible Other Pool (5 category tabs)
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
        let matches = search_midway_heroes(db, props.hero_query);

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
                let d_h = dispatch.clone();
                let hid = resolve_hero_id(props.hero_db, &h.npc);
                let h_label = hero_name(lang, &h.npc, &h.zh, &h.en);
                let selected = h.npc == session.hero_npc;
                row = row.child(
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
                    .flex_1()
                    .min_w(px(0.0))
                    .p(px(3.0))
                    .rounded(px(2.0))
                    .bg(if selected {
                        p.gold_plate_bg
                    } else {
                        p.bg_card
                    })
                    .border_1()
                    .border_color(if selected {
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
