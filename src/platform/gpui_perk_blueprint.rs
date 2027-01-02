//! Collapsible Difficulty 6 48-Point Upgrade Tree Blueprint (`PerkTree48`) panel for GPUI Midway sidebar.
//!
//! Consumes `perk_tree_d6::solve_perk_tree_blueprint_48` and `pregame::PERK_COSTS` to render a compact
//! 8×8 dot-matrix & per-row point budget allocation with milestone highlights (Col 4 & Col 8) in EN/ZH.

use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, FontWeight, IntoElement, ParentElement,
    SharedString, Styled, Window,
};

use crate::core::i18n::{
    perk_tree_48_subtitle, perk_tree_48_title, perk_tree_milestone_hint, perk_tree_row_name,
};
use crate::core::midway::data::Archetype;
use crate::core::midway::perk_tree_d6::solve_perk_tree_blueprint_48;
use crate::core::midway::pregame::PERK_COSTS;
use crate::core::midway::recommend::MidwaySectionId;
use crate::platform::gpui_midway::{render_midway_section_bar, MidwayAction, MidwayViewProps};
use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, tnum_features, PanoramaTheme, FONT_NUM, FONT_UI,
};

fn derive_kit_tags(archetype: Archetype, dynamic_survival: bool) -> Vec<&'static str> {
    let mut tags = Vec::with_capacity(3);
    match archetype {
        Archetype::Physical => tags.push("phys"),
        Archetype::Magic => tags.push("magic"),
        Archetype::Frontline => tags.push("survival"),
        Archetype::Support => tags.push("econ"),
    }
    if dynamic_survival {
        tags.push("glass_cannon");
    }
    tags
}

fn row_points_spent(row: usize, lit_cols: u8) -> u32 {
    let cnt = (lit_cols as usize).min(8);
    (0..cnt).map(|c| PERK_COSTS[row][c] as u32).sum()
}

/// Render the collapsible `PerkTree48` Difficulty 6 48-point upgrade blueprint section.
pub fn render_section_perk_tree_48<F>(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let session = props.session;
    let open = props.transient.perk_tree_open;

    let tags = derive_kit_tags(
        session.board.archetype,
        session.board.dynamic_slots.triggered_survival_flex,
    );
    let plan = solve_perk_tree_blueprint_48(&session.hero_npc, session.board.archetype, &tags);
    let total_pts: u32 = plan
        .iter()
        .enumerate()
        .map(|(r, &k)| row_points_spent(r, k))
        .sum();

    // Collapsed summary: highlight top milestone rows (cols >= 4) + total budget badge
    let key_rows: Vec<&str> = plan
        .iter()
        .enumerate()
        .filter(|(_, &k)| k >= 4)
        .take(3)
        .map(|(r, _)| perk_tree_row_name(lang, r))
        .collect();
    let summary_text = if key_rows.is_empty() {
        format!("{total_pts}/48 pt")
    } else {
        format!("{} · {total_pts}pt", key_rows.join("·"))
    };

    let summary_el = (!open).then(|| {
        div()
            .font_family(FONT_NUM)
            .font_features(tnum_features())
            .text_size(px(10.0))
            .line_height(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text_sand)
            .whitespace_nowrap()
            .child(SharedString::from(summary_text))
            .into_any_element()
    });

    let title = perk_tree_48_title(lang);

    let d_toggle = dispatch;
    let header_bar = render_midway_section_bar(
        "mw-sec-perk-tree-48",
        title,
        None,
        None,
        summary_el,
        None,
        open,
        t,
        move |_, w, cx| d_toggle(MidwayAction::ToggleSection(MidwaySectionId::PerkTree48), w, cx),
    );

    if !open {
        return header_bar;
    }

    let mut well = div()
        .w_full()
        .bg(t.well_obsidian)
        .shadow(t.well_inset_shadow())
        .border_t_1()
        .border_color(rgba_scaled(0x040207E8, t.alphas.border_alpha))
        .px(px(8.0))
        .py(px(6.0))
        .flex()
        .flex_col()
        .gap(px(4.0));

    // Sub-header with global DP badge & total point allocation
    let sub_hdr = div()
        .w_full()
        .pb(px(3.0))
        .border_b_1()
        .border_color(rgba_scaled(0x523F2B64, t.alphas.border_alpha))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.text_sand)
                .child(SharedString::from(perk_tree_48_subtitle(lang))),
        )
        .child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(2.0))
                .bg(rgba_scaled(0x4A3820B8, t.alphas.card_alpha))
                .border_1()
                .border_color(hex_alpha(0xD8AE58, t.alphas.border_alpha))
                .font_family(FONT_NUM)
                .font_features(tnum_features())
                .text_size(px(10.0))
                .line_height(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(t.accent_gold_coin)
                .whitespace_nowrap()
                .child(SharedString::from(format!("{total_pts}/48 pt"))),
        );
    well = well.child(sub_hdr);

    // Compact 8-row × 8-column dot matrix
    for (r, &lit) in plan.iter().enumerate() {
        let row_name = perk_tree_row_name(lang, r);
        let spent = row_points_spent(r, lit);
        let milestone_hint = if lit >= 8 {
            Some(perk_tree_milestone_hint(lang, r, true))
        } else if lit >= 4 {
            Some(perk_tree_milestone_hint(lang, r, false))
        } else {
            None
        };

        let mut dots = div().flex().items_center().gap(px(3.5));
        for (c, &cost_lbl) in PERK_COSTS[r].iter().enumerate() {
            let is_lit = c < lit as usize;
            let is_milestone = c == 3 || c == 7;
            let box_sz = if is_milestone { 12.0 } else { 10.0 };
            let bg = if is_lit && is_milestone {
                hex_alpha(0xE8BC54, t.alphas.card_alpha)
            } else if is_lit {
                hex_alpha(0x46B872, t.alphas.card_alpha)
            } else {
                rgba_scaled(0x1B1622C8, t.alphas.card_alpha)
            };
            let border = if is_lit && is_milestone {
                hex_alpha(0xFFE08A, t.alphas.border_alpha)
            } else if is_lit {
                hex_alpha(0x6CE096, t.alphas.border_alpha)
            } else if is_milestone {
                hex_alpha(0x6E5634, t.alphas.border_alpha)
            } else {
                hex_alpha(0x362C28, t.alphas.border_alpha)
            };

            dots = dots.child(
                div()
                    .w(px(box_sz))
                    .h(px(box_sz))
                    .rounded(px(if is_milestone { 2.5 } else { 1.5 }))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(is_milestone, |el| {
                        el.font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(9.0))
                            .line_height(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if is_lit {
                                hex_alpha(0x1A120A, 1.0)
                            } else {
                                t.text_ash
                            })
                            .child(SharedString::from(cost_lbl.to_string()))
                    }),
            );
        }

        let row_el = div()
            .w_full()
            .min_h(px(19.0))
            .px(px(4.0))
            .py(px(1.5))
            .rounded(px(2.0))
            .when(lit >= 4, |el| {
                el.bg(rgba_scaled(0x261E1988, t.alphas.card_alpha))
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .w(px(66.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(9.5))
                            .line_height(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if lit >= 4 {
                                t.accent_gold_crown
                            } else {
                                t.text_ash
                            })
                            .child(SharedString::from(format!("R{}", r + 1))),
                    )
                    .child(
                        div()
                            .font_family(FONT_UI)
                            .text_size(px(10.0))
                            .line_height(px(13.0))
                            .font_weight(if lit >= 4 {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if lit > 0 { t.text_ivory } else { t.text_ash })
                            .truncate()
                            .child(SharedString::from(row_name)),
                    ),
            )
            .child(dots)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(5.0))
                    .when_some(milestone_hint, |el, hint| {
                        el.child(
                            div()
                                .px(px(4.0))
                                .py(px(0.5))
                                .rounded(px(2.0))
                                .bg(rgba_scaled(0x47341BA8, t.alphas.card_alpha))
                                .border_1()
                                .border_color(rgba_scaled(0xC89E4C88, t.alphas.border_alpha))
                                .font_family(FONT_UI)
                                .text_size(px(9.5))
                                .line_height(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.accent_gold_coin)
                                .whitespace_nowrap()
                                .child(SharedString::from(hint)),
                        )
                    })
                    .child(
                        div()
                            .w(px(36.0))
                            .text_right()
                            .flex_shrink_0()
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(10.0))
                            .line_height(px(13.0))
                            .font_weight(if spent > 0 {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if spent > 0 {
                                t.text_ivory
                            } else {
                                t.text_ash
                            })
                            .whitespace_nowrap()
                            .child(SharedString::from(format!("{spent}pt"))),
                    ),
            );

        well = well.child(row_el);
    }

    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(header_bar)
        .child(well)
        .into_any_element()
}
