//! Dynamic Flex Slots 5–6 and Endgame 6-Slotted Upgrade / Augment Socket guidance panels.
//!
//! Isolated from `gpui_midway.rs` to keep the GPUI Midway sidebar modular and maintainable.
//! Consumes `RecommendationBoard::dynamic_slots` (`ActiveDynamicSlots`) and `shop_d6_ev` life-risk math.

use gpui::{
    div, img, prelude::FluentBuilder, px, AnyElement, FontWeight, IntoElement, ObjectFit,
    ParentElement, SharedString, Styled, StyledImage,
};

use crate::core::i18n::{
    dynamic_flex_early_tempo_prefix, dynamic_flex_title, dynamic_flex_trigger_badge,
    endgame_carrier_role_tag, endgame_life_priority_label, endgame_six_slotted_title,
    endgame_socket_focus_dir, item_name,
};
use crate::core::midway::data::Archetype;
use crate::core::midway::shop_d6_ev::diff6_life_risk_pp;
use crate::platform::gpui_midway::MidwayViewProps;
use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, tnum_features, PanoramaTheme, FLEX_ICON_H_DIP, FLEX_ICON_W_DIP,
    FONT_NUM, FONT_UI,
};

fn format_gold_short(gold: i32) -> String {
    if gold >= 1000 {
        format!("{},{:03}", gold / 1000, gold % 1000)
    } else {
        gold.to_string()
    }
}

/// Render Dynamic Flex Slots 5–6 (when survival flex or early tempo transition is active).
pub fn render_dynamic_flex_slots_panel(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
) -> Option<AnyElement> {
    let dyn_slots = &props.session.board.dynamic_slots;
    if !dyn_slots.triggered_survival_flex && !dyn_slots.triggered_early_tempo {
        return None;
    }

    let lang = props.lang;
    let db = props.midway_db;
    let lives = props.session.lives.unwrap_or(2);

    let mut panel = div()
        .w_full()
        .px(px(8.0))
        .py(px(4.5))
        .bg(rgba_scaled(0x161220D4, t.alphas.card_alpha))
        .border_t_1()
        .border_color(rgba_scaled(0x6E563478, t.alphas.border_alpha))
        .flex()
        .flex_col()
        .gap(px(3.5));

    if dyn_slots.triggered_survival_flex && !dyn_slots.survival_flex_slots.is_empty() {
        let low_life = lives <= 1;
        let trigger_badge = dynamic_flex_trigger_badge(lang, low_life);

        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.accent_gold_coin)
                    .child(SharedString::from(dynamic_flex_title(lang))),
            )
            .child(
                div()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(2.0))
                    .bg(if low_life {
                        rgba_scaled(0x523414CC, t.alphas.card_alpha)
                    } else {
                        rgba_scaled(0x182A36C4, t.alphas.card_alpha)
                    })
                    .border_1()
                    .border_color(if low_life {
                        hex_alpha(0xF2C45A, t.alphas.border_alpha)
                    } else {
                        hex_alpha(0x63CEE8, t.alphas.border_alpha)
                    })
                    .font_family(FONT_UI)
                    .text_size(px(9.5))
                    .line_height(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if low_life {
                        hex_alpha(0xFCE083, 1.0)
                    } else {
                        hex_alpha(0xA6E4F2, 1.0)
                    })
                    .whitespace_nowrap()
                    .child(SharedString::from(trigger_badge)),
            );

        let mut cards_row = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));

        for (idx, item_id) in dyn_slots.survival_flex_slots.iter().take(2).enumerate() {
            let slot_tag = format!("S{}", 5 + idx);
            let (name, cost, icon_id) = if let Some(it) = db.item(item_id) {
                (
                    item_name(lang, &it.id, &it.zh, &it.en),
                    it.cost,
                    it.icon_id,
                )
            } else {
                (item_id.clone(), 0, 0)
            };

            let card = div()
                .flex_1()
                .min_w(px(140.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(2.5))
                .bg(rgba_scaled(0x211A2AC8, t.alphas.card_alpha))
                .border_1()
                .border_color(rgba_scaled(0xA6834498, t.alphas.border_alpha))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(4.0))
                        .py(px(1.5))
                        .rounded(px(2.0))
                        .bg(rgba_scaled(0x3B2C18D0, t.alphas.card_alpha))
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(9.5))
                        .line_height(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.accent_gold_coin)
                        .flex_shrink_0()
                        .child(SharedString::from(slot_tag)),
                )
                .child(
                    div()
                        .w(px(FLEX_ICON_W_DIP + 2.0))
                        .h(px(FLEX_ICON_H_DIP + 2.0))
                        .p(px(1.0))
                        .bg(t.socket_frame_black)
                        .border_1()
                        .border_color(hex_alpha(0x7B603D, t.alphas.border_alpha))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(props.assets.item_icon(icon_id), |el, im| {
                            el.child(
                                img(im)
                                    .w(px(FLEX_ICON_W_DIP))
                                    .h(px(FLEX_ICON_H_DIP))
                                    .object_fit(ObjectFit::Fill),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .font_family(FONT_UI)
                                .text_size(px(10.5))
                                .line_height(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_ivory)
                                .truncate()
                                .child(SharedString::from(name)),
                        )
                        .when(cost > 0, |el| {
                            el.child(
                                div()
                                    .font_family(FONT_NUM)
                                    .font_features(tnum_features())
                                    .text_size(px(9.5))
                                    .line_height(px(11.5))
                                    .text_color(t.text_sand)
                                    .child(SharedString::from(format_gold_short(cost))),
                            )
                        }),
                );
            cards_row = cards_row.child(card);
        }

        panel = panel.child(header).child(cards_row);
    }

    if dyn_slots.triggered_early_tempo && !dyn_slots.early_transitions.is_empty() {
        let mut tempo_row = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(5.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_sand)
                    .child(SharedString::from(dynamic_flex_early_tempo_prefix(lang))),
            );
        for tid in dyn_slots.early_transitions.iter().take(2) {
            let lbl = if let Some(it) = db.item(tid) {
                item_name(lang, &it.id, &it.zh, &it.en)
            } else {
                tid.clone()
            };
            tempo_row = tempo_row.child(
                div()
                    .px(px(5.0))
                    .py(px(1.5))
                    .rounded(px(2.0))
                    .bg(rgba_scaled(0x231E2DC0, t.alphas.card_alpha))
                    .border_1()
                    .border_color(rgba_scaled(0x6E563480, t.alphas.border_alpha))
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(13.0))
                    .text_color(t.text_ivory)
                    .child(SharedString::from(lbl)),
            );
        }
        panel = panel.child(tempo_row);
    }

    Some(panel.into_any_element())
}

/// Render Endgame 6-Slotted Upgrade / Augment Socket guidance panel when core kit is near/at full build.
pub fn render_endgame_six_slotted_panel(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
) -> Option<AnyElement> {
    let session = props.session;
    let active_kit = session.board.active_kit()?;
    let owned_slots = active_kit.slots.iter().filter(|s| s.owned).count();
    let is_endgame = owned_slots >= 4 || session.bag.len() >= 5 || session.round >= 10;
    if !is_endgame {
        return None;
    }

    let lang = props.lang;
    let lives = session.lives.unwrap_or(2);
    let round = session.round.max(1);
    let is_pre_boss = round % 5 == 0 || round >= 14;
    let life_risk_pp = diff6_life_risk_pp(lives, round, is_pre_boss);

    let (life_prio_label, life_urgent) =
        endgame_life_priority_label(lang, lives, life_risk_pp, is_pre_boss);

    let arch_idx = match session.board.archetype {
        Archetype::Physical => 0,
        Archetype::Magic => 1,
        Archetype::Frontline => 2,
        Archetype::Support => 3,
    };
    let focus_dir = endgame_socket_focus_dir(lang, arch_idx);

    // Pick top 3 owned or core kit slots as primary socket carriers
    let mut carriers: Vec<_> = active_kit.slots.iter().filter(|s| s.owned).take(3).collect();
    if carriers.is_empty() {
        carriers = active_kit.slots.iter().take(3).collect();
    }

    let mut carriers_row = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.0));

    for (idx, slot) in carriers.iter().enumerate() {
        let sname = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
        let role_tag = endgame_carrier_role_tag(lang, idx == 0);
        carriers_row = carriers_row.child(
            div()
                .px(px(5.0))
                .py(px(3.0))
                .rounded(px(2.0))
                .bg(rgba_scaled(0x20192AC8, t.alphas.card_alpha))
                .border_1()
                .border_color(if idx == 0 {
                    hex_alpha(0xD8AE58, t.alphas.border_alpha)
                } else {
                    rgba_scaled(0x6E563480, t.alphas.border_alpha)
                })
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .w(px(22.0))
                        .h(px(16.0))
                        .bg(t.socket_frame_black)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when_some(props.assets.item_icon(slot.icon_id), |el, im| {
                            el.child(
                                img(im)
                                    .w(px(20.0))
                                    .h(px(14.0))
                                    .object_fit(ObjectFit::Fill),
                            )
                        }),
                )
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_ivory)
                        .whitespace_nowrap()
                        .child(SharedString::from(sname)),
                )
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(9.0))
                        .line_height(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if idx == 0 {
                            t.accent_gold_coin
                        } else {
                            hex_alpha(0x8CD5E8, 1.0)
                        })
                        .whitespace_nowrap()
                        .child(SharedString::from(role_tag)),
                ),
        );
    }

    let title_str = endgame_six_slotted_title(lang, owned_slots);

    Some(
        div()
            .w_full()
            .px(px(8.0))
            .py(px(4.5))
            .bg(rgba_scaled(0x141720D8, t.alphas.card_alpha))
            .border_t_1()
            .border_color(hex_alpha(0x527888, t.alphas.border_alpha))
            .flex()
            .flex_col()
            .gap(px(3.5))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family(FONT_UI)
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent_gold_coin)
                            .child(SharedString::from(title_str)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px(px(6.0))
                    .py(px(3.0))
                    .rounded(px(2.0))
                    .bg(if life_urgent {
                        rgba_scaled(0x523414C8, t.alphas.card_alpha)
                    } else {
                        rgba_scaled(0x152730B8, t.alphas.card_alpha)
                    })
                    .border_1()
                    .border_color(if life_urgent {
                        hex_alpha(0xF2C45A, t.alphas.border_alpha)
                    } else {
                        hex_alpha(0x528E9E, t.alphas.border_alpha)
                    })
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if life_urgent {
                        hex_alpha(0xFCE083, 1.0)
                    } else {
                        hex_alpha(0xA6E4F2, 1.0)
                    })
                    .child(SharedString::from(life_prio_label)),
            )
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(13.5))
                    .text_color(t.text_sand)
                    .child(SharedString::from(focus_dir)),
            )
            .child(carriers_row)
            .into_any_element(),
    )
}
