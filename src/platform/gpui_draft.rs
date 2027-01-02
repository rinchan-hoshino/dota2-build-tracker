//! Mode 1 (Ranked Draft BP) GPUI view — Panorama Dark-Timber & Tarnished-Brass Stage HUD (v0.6+).
//!
//! Full 100% parity with all 12 Mode 1 BP features (`DIVERGE_DESIGN.md` §4.3 & §4.4):
//! - `28.0 DIP` tactical control bar: sunken `[AP | CM]` toggle, perspective switch button with
//!   Radiant/Dire crown, live sync status badge, and `[Reset]` Danger bevel button.
//! - Conditional `26.0 DIP` `-gamestateintegration` launch option copy bar (when disconnected).
//! - Radiant vs Dire win-rate tug-of-war balance bar with `50%` brass center marker + Captain's
//!   Mode 24-step sequence rail (`CM_SEQUENCE_24`).
//! - 5v5 lossless `16:9` hero pick stage (`57x32 DIP` portraits, `10.5px` names, left-click search /
//!   right-click clear) + perspective brass left spine.
//! - Compact dual-faction Ban strip with lossless `16:9` portraits + diagonal crimson slash `╲`.
//! - 6-role filter rail (`Auto | Pos 1..5`) + `[★ Comfort]` toggle + conditional crimson role-gap
//!   alert strip.
//! - Pick / Ban recommendation tabs + Top-5 `42.0 DIP` tactical cards (`52x29 DIP` `16:9` portraits,
//!   color-coded counter/synergy chips, `tnum` delta/WR, standalone `24x24` comfort star button).
//! - Unified high-occlusion (`theme.for_popover()`, `>= 0.96`) `420.0 DIP` IME hero search modal.
//!
//! Zero bare CJK strings (all localized via `crate::core::i18n`); zero Emoji; zero legacy styles.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, ease_out_quint, img, linear_color_stop, linear_gradient, prelude::FluentBuilder, px, rgba,
    Animation, AnimationExt, AnyElement, App, BoxShadow, CursorStyle, ElementId, Entity,
    FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Point,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use gpui_component::input::{Input, InputState};

use crate::core::engine::{DraftReport, Recommendation};
use crate::core::i18n::{format_cm_step_label, role_name_i18n, tr, Language, UiKey};
use crate::core::model::{
    DraftAction, DraftMode, DraftState, HeroDb, Side, SlotTarget, CM_SEQUENCE_24,
};
use crate::core::search::SearchHit;
use crate::core::ui_nav::GSI_LAUNCH_OPTION;
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_bevel::{
    ban_diagonal_slash_overlay, ban_empty_icon, checkmark_icon, copy_icon, cycle_arrow_icon,
    diamond_emblem, faceted_gem_winrate_bar, fading_hairline_divider, outer_shell_molding_overlay,
    panorama_bevel_control, star_icon, topbar_icon, wood_stage_backdrop, BevelSpec, BevelTone,
    TopbarIcon,
};
use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, tnum_features, PanoramaTheme, CONTENT_PAD_X_DIP, FONT_DISPLAY,
    FONT_NUM, FONT_UI,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftUiAction {
    ToggleDraftMode,
    SwitchPerspective,
    ResetDraft,
    CopyGsiOption,
    OpenSlotSearch(SlotTarget),
    ClearSlot(SlotTarget),
    CloseSearch,
    SelectSearchHit(u16),
    SetRoleFilter(Option<usize>),
    ToggleComfortOnly,
    SetRecTab(DraftAction),
    ApplyRecommendation(u16, DraftAction),
    ToggleComfortHero(u16),
}

pub struct DraftViewProps<'a> {
    pub lang: Language,
    pub db: &'a HeroDb,
    pub draft: &'a DraftState,
    pub report: &'a DraftReport,
    pub comfort_heroes: &'a HashSet<u16>,
    pub assets: &'a Arc<GpuiAssetCache>,
    pub gsi_connected: bool,
    pub gsi_opt_present: bool,
    pub gsi_opt_copied: bool,
    pub active_slot: Option<SlotTarget>,
    pub search_active: bool,
    pub search_hits: &'a [SearchHit],
    pub selected_hit_idx: usize,
    pub rec_tab: DraftAction,
    pub draft_search_input: &'a Entity<InputState>,
}

fn render_pick_slot<F>(
    side: Side,
    idx: usize,
    hero_id: Option<u16>,
    props: &DraftViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let target = match side {
        Side::Radiant => SlotTarget::RadiantPick(idx),
        Side::Dire => SlotTarget::DirePick(idx),
    };
    let is_active = props.active_slot == Some(target);
    let side_crown = match side {
        Side::Radiant => t.radiant_green,
        Side::Dire => t.dire_crimson,
    };
    let ca = t.alphas.card_alpha;
    let ba = t.alphas.border_alpha;
    let d_open = dispatch.clone();
    let d_clear = dispatch;

    let name_str = hero_id
        .and_then(|id| props.db.hero(id))
        .map(|h| h.localized_name(props.lang))
        .unwrap_or_else(|| format!("#{}", idx + 1));

    // Dota 2 Panorama Native Hero Shrine Pick Card (50.0 DIP height, ZERO bottom grey text bar!)
    if let Some(im) = hero_id.and_then(|id| props.assets.hero_portrait(id)) {
        let top_glow = match side {
            Side::Radiant => linear_gradient(
                180.0,
                linear_color_stop(rgba_scaled(0x2ECC7154, ca), 0.0),
                linear_color_stop(rgba_scaled(0x2ECC7100, ca), 1.0),
            ),
            Side::Dire => linear_gradient(
                180.0,
                linear_color_stop(rgba_scaled(0xE048385C, ca), 0.0),
                linear_color_stop(rgba_scaled(0xE0483800, ca), 1.0),
            ),
        };
        let border_col = if is_active {
            t.accent_gold_coin
        } else {
            hex_alpha(0x324252, ba)
        };
        let hover_border = t.accent_gold_coin;
        let press_border = t.accent_gold_rim;
        let hover_shadow = vec![BoxShadow {
            color: rgba_scaled(0xDFBA6858, ba),
            offset: Point::new(px(0.0), px(0.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.5),
            inset: false,
        }];
        let press_shadow = vec![BoxShadow {
            color: rgba_scaled(0x000000B0, ca),
            offset: Point::new(px(0.0), px(1.0)),
            blur_radius: px(3.0),
            spread_radius: px(0.0),
            inset: true,
        }];

        let mut card = div()
            .id(ElementId::Name(SharedString::from(format!(
                "bp-slot-{side:?}-{idx}"
            ))))
            .relative()
            .flex_1()
            .min_w(px(0.0))
            .h(px(50.0))
            .rounded(px(1.5))
            .overflow_hidden()
            .bg(t.socket_frame_black)
            .border_1()
            .border_color(border_col);
        if t.click_through {
            card = card.cursor(CursorStyle::Arrow);
        } else {
            card = card
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.border_color(hover_border).shadow(hover_shadow.clone()))
                .active(move |s| {
                    s.border_color(press_border)
                        .shadow(press_shadow.clone())
                        .opacity(0.88)
                        .pt(px(1.0))
                })
                .on_click(move |_, w, cx| d_open(DraftUiAction::OpenSlotSearch(target), w, cx))
                .on_mouse_down(MouseButton::Right, move |_, w, cx| {
                    d_clear(DraftUiAction::ClearSlot(target), w, cx);
                });
        }
        return card
            // 1. Full-bleed 16:9 Valve official portrait
            .child(
                img(im)
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover),
            )
            // 2. Top 2px crisp faction luminous crown + 28% inward faction diffused top-light
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(16.0))
                    .bg(top_glow),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(2.0))
                    .bg(if is_active {
                        t.accent_gold_coin
                    } else {
                        side_crown
                    }),
            )
            // 3. Bottom 48% smooth dark shadow scrim with pure white hero name directly overlaid
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(25.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x05080D00), 0.0),
                        linear_color_stop(rgba(0x04070BF6), 0.85),
                    ))
                    .px(px(3.0))
                    .pb(px(2.5))
                    .flex()
                    .items_end()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .font_family(FONT_UI)
                            .text_size(px(10.5))
                            .line_height(px(12.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(hex_alpha(0xFAFDFE, t.alphas.foreground_alpha))
                            .text_center()
                            .truncate()
                            .child(SharedString::from(name_str)),
                    ),
            )
            .into_any_element();
    }

    // Empty unpicked slot: deeply sunken dark obsidian shrine (NO harsh solid box outline).
    // Active current-turn slot (#3) illuminates with warm champagne-gold top halo & soft rim.
    let empty_bg = if is_active {
        linear_gradient(
            180.0,
            linear_color_stop(rgba_scaled(0x2B2518CC, ca), 0.0),
            linear_color_stop(hex_alpha(0x080B10, ca), 0.68),
        )
    } else {
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x080C11, ca), 0.0),
            linear_color_stop(hex_alpha(0x06090D, ca), 1.0),
        )
    };
    let hover_bg = linear_gradient(
        180.0,
        linear_color_stop(hex_alpha(0x16202B, ca), 0.0),
        linear_color_stop(hex_alpha(0x0D141C, ca), 1.0),
    );
    let border_col = if is_active {
        t.accent_gold_rim
    } else {
        rgba_scaled(0x222E3B62, ba)
    };
    let hover_border = t.accent_gold_coin;
    let press_bg = hex_alpha(0x090F16, ca);
    let empty_hover_shadow = vec![BoxShadow {
        color: rgba_scaled(0xDFBA6844, ba),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(5.0),
        spread_radius: px(0.0),
        inset: false,
    }];

    let mut empty_card = div()
        .id(ElementId::Name(SharedString::from(format!(
            "bp-slot-{side:?}-{idx}"
        ))))
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .h(px(50.0))
        .rounded(px(1.5))
        .overflow_hidden()
        .bg(empty_bg)
        .border_1()
        .border_color(border_col)
        .shadow(t.well_inset_shadow())
        .flex()
        .flex_col();
    if t.click_through {
        empty_card = empty_card.cursor(CursorStyle::Arrow);
    } else {
        empty_card = empty_card
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| {
                s.bg(hover_bg)
                    .border_color(hover_border)
                    .shadow(empty_hover_shadow.clone())
            })
            .active(move |s| s.bg(press_bg).pt(px(1.0)))
            .on_click(move |_, w, cx| d_open(DraftUiAction::OpenSlotSearch(target), w, cx))
            .on_mouse_down(MouseButton::Right, move |_, w, cx| {
                d_clear(DraftUiAction::ClearSlot(target), w, cx);
            });
    }
    empty_card
        // Active current-turn warm champagne-gold top crown + glow; quiet empty slots get a faint hairline only
        .child(
            div()
                .w_full()
                .h(px(if is_active { 2.0 } else { 1.0 }))
                .flex_shrink_0()
                .bg(if is_active {
                    t.accent_gold_coin
                } else {
                    match side {
                        Side::Radiant => rgba_scaled(0x2ECC7138, ba),
                        Side::Dire => rgba_scaled(0xE0483838, ba),
                    }
                }),
        )
        .when(is_active, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left_0()
                    .right_0()
                    .h(px(16.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba_scaled(0xDFBA6836, ca), 0.0),
                        linear_color_stop(rgba_scaled(0xDFBA6800, ca), 1.0),
                    )),
            )
        })
        .child(
            div()
                .w_full()
                .flex_1()
                .min_h(px(0.0))
                .px(px(2.0))
                .py(px(4.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .text_size(px(13.0))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if is_active {
                            t.accent_gold_coin
                        } else {
                            hex_alpha(0x2B3846, t.alphas.foreground_alpha)
                        })
                        .child("+"),
                )
                .child(
                    div()
                        .w_full()
                        .font_family(FONT_NUM)
                        .text_size(px(9.5))
                        .line_height(px(11.5))
                        .font_weight(if is_active {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if is_active {
                            t.accent_gold_crown
                        } else {
                            hex_alpha(0x4E6173, t.alphas.foreground_alpha)
                        })
                        .text_center()
                        .truncate()
                        .child(SharedString::from(name_str)),
                ),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_ban_chip<F>(
    side: Side,
    idx: usize,
    hero_id: Option<u16>,
    chip_w: f32,
    chip_h: f32,
    props: &DraftViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let target = match side {
        Side::Radiant => SlotTarget::RadiantBan(idx),
        Side::Dire => SlotTarget::DireBan(idx),
    };
    let is_active = props.active_slot == Some(target);
    let ba = t.alphas.border_alpha;
    let d_open = dispatch.clone();
    let d_clear = dispatch;
    let hover_border = t.accent_gold_coin;
    let ban_hover_shadow = vec![BoxShadow {
        color: rgba_scaled(0xE0483848, ba),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(4.5),
        spread_radius: px(0.0),
        inset: false,
    }];

    let inner_w = (chip_w - 2.0).max(16.0);
    let inner_h = (chip_h - 2.0).max(9.0);

    let mut chip = div()
        .id(ElementId::Name(SharedString::from(format!(
            "bp-ban-{side:?}-{idx}"
        ))))
        .relative()
        .w(px(chip_w))
        .h(px(chip_h))
        .rounded(px(1.0))
        .bg(t.socket_frame_black)
        .border_1()
        .border_color(if is_active {
            t.accent_gold_coin
        } else if hero_id.is_some() {
            hex_alpha(0x782828, ba)
        } else {
            hex_alpha(0x253240, ba)
        })
        .overflow_hidden()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center();
    if t.click_through {
        chip = chip.cursor(CursorStyle::Arrow);
    } else {
        chip = chip
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| {
                s.border_color(hover_border)
                    .shadow(ban_hover_shadow.clone())
            })
            .active(move |s| s.opacity(0.82).pt(px(1.0)))
            .on_click(move |_, w, cx| d_open(DraftUiAction::OpenSlotSearch(target), w, cx))
            .on_mouse_down(MouseButton::Right, move |_, w, cx| {
                d_clear(DraftUiAction::ClearSlot(target), w, cx);
            });
    }
    chip
        .when_some(
            hero_id.and_then(|id| props.assets.hero_portrait(id)),
            |el, im| {
                el.child(
                    img(im)
                        .w(px(inner_w))
                        .h(px(inner_h))
                        .object_fit(ObjectFit::Fill),
                )
                .child(ban_diagonal_slash_overlay(*t))
            },
        )
        .when(hero_id.is_none(), |el| {
            el.child(ban_empty_icon(
                (inner_h - 2.0).clamp(8.5, 11.0),
                t.text_ash,
            ))
        })
        .into_any_element()
}

fn reason_chip_color(reason: &str, lang: Language, t: &PanoramaTheme) -> gpui::Hsla {
    let counters_kw = tr(lang, UiKey::DraftReasonCounters);
    let denies_kw = tr(lang, UiKey::DraftReasonDenies);
    let threat_kw = tr(lang, UiKey::DraftReasonThreat);
    if reason.contains(threat_kw) {
        t.text_dire_red
    } else if reason.contains(counters_kw) || reason.contains(denies_kw) {
        t.text_emerald_soft
    } else {
        t.accent_gold_crown
    }
}

fn render_rec_card<F>(
    idx: usize,
    rec: &Recommendation,
    action: DraftAction,
    props: &DraftViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let is_comfort = props.comfort_heroes.contains(&rec.hero_id);
    let h_name = props
        .db
        .hero(rec.hero_id)
        .map(|h| h.localized_name(lang))
        .unwrap_or_else(|| rec.en.clone());
    let role_str = role_name_i18n(rec.best_role, lang);
    let hid = rec.hero_id;
    let ba = t.alphas.border_alpha;

    let d_apply = dispatch.clone();
    let d_star = dispatch;

    let ca = t.alphas.card_alpha;
    let delta_col = if rec.delta_pct >= 2.0 {
        t.accent_gold_coin
    } else if rec.delta_pct >= 0.0 {
        t.text_emerald_bright
    } else {
        t.text_dire_red
    };

    let row_bg = if idx == 0 {
        Some(linear_gradient(
            90.0,
            linear_color_stop(rgba_scaled(0xC9A45C22, ca), 0.0),
            linear_color_stop(rgba_scaled(0xC9A45C00, ca), 0.45),
        ))
    } else {
        None
    };
    let hover_bg = linear_gradient(
        90.0,
        linear_color_stop(rgba_scaled(0x2B3F5480, ca), 0.0),
        linear_color_stop(rgba_scaled(0x18253448, ca), 1.0),
    );
    let press_bg = rgba_scaled(0x0B131EB8, ca);
    let star_hover = rgba_scaled(0x2E3F52A4, ca);
    let star_press = rgba_scaled(0x141F2DC8, ca);
    let star_hover_border = t.accent_gold_rim;
    let rec_group = SharedString::from(format!("bp-rec-{action:?}-{idx}"));
    let portrait_hover_border = t.accent_gold_coin;
    let portrait_hover_shadow = vec![BoxShadow {
        color: rgba_scaled(0xDFBA6848, ba),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(4.5),
        spread_radius: px(0.0),
        inset: false,
    }];

    let mut rec_body = div()
        .id(ElementId::Name(rec_group.clone()))
        .group(rec_group.clone())
        .flex_1()
        .min_w(px(0.0))
        .pl(px(5.0))
        .pr(px(6.0))
        .py(px(3.0))
        .flex()
        .items_center()
        .gap(px(7.0));
    if t.click_through {
        rec_body = rec_body.cursor(CursorStyle::Arrow);
    } else {
        rec_body = rec_body
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(press_bg).pt(px(1.0)))
            .on_click(move |_, w, cx| {
                d_apply(DraftUiAction::ApplyRecommendation(hid, action), w, cx);
            });
    }

    let mut star_btn = div()
        .id(ElementId::Name(SharedString::from(format!(
            "bp-rec-star-{action:?}-{idx}"
        ))))
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(2.0))
        .border_1()
        .border_color(if is_comfort {
            rgba_scaled(0xC9A45C66, ba)
        } else {
            hex_alpha(0x000000, 0.0)
        })
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(star_icon(
            11.0,
            is_comfort,
            if is_comfort {
                t.accent_gold_coin
            } else {
                t.text_muted
            },
        ));
    if t.click_through {
        star_btn = star_btn.cursor(CursorStyle::Arrow);
    } else {
        let star_glow = vec![BoxShadow {
            color: rgba_scaled(0xDFBA6844, ba),
            offset: Point::new(px(0.0), px(0.0)),
            blur_radius: px(4.0),
            spread_radius: px(0.0),
            inset: false,
        }];
        star_btn = star_btn
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| {
                s.bg(star_hover)
                    .border_color(star_hover_border)
                    .shadow(star_glow.clone())
            })
            .active(move |s| s.bg(star_press).pt(px(1.0)))
            .on_click(move |_, w, cx| {
                d_star(DraftUiAction::ToggleComfortHero(hid), w, cx);
            });
    }

    // Borderless deeply recessed slate row (ZERO nested 90° bevel card boxes!)
    div()
        .w_full()
        .min_h(px(41.0))
        .flex_shrink_0()
        .when_some(row_bg, |el, bg| el.bg(bg))
        .flex()
        .items_center()
        .pr(px(6.0))
        // Restrained champagne-gold left accent bar strictly for #1 recommendation
        .child(
            div()
                .w(px(2.5))
                .h(px(30.0))
                .rounded_r(px(1.0))
                .flex_shrink_0()
                .when(idx == 0, |el| el.bg(t.accent_gold_crown)),
        )
        // Main clickable recommendation body
        .child(
            rec_body
                // Rank #1..#5
                .child(
                    div()
                        .w(px(16.0))
                        .flex_shrink_0()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if idx == 0 {
                            t.accent_gold_coin
                        } else {
                            t.text_ash
                        })
                        .child(SharedString::from(format!("#{}", idx + 1))),
                )
                // Embedded 54x30 DIP (16:9) Valve official hero portrait in brushed dark-steel bezel
                .when_some(props.assets.hero_portrait(rec.hero_id), |el, im| {
                    let rg = rec_group.clone();
                    let phs = portrait_hover_shadow.clone();
                    el.child(
                        div()
                            .w(px(56.0))
                            .h(px(32.0))
                            .p(px(1.0))
                            .bg(t.socket_frame_black)
                            .border_1()
                            .border_color(if idx == 0 {
                                t.accent_gold_rim
                            } else {
                                hex_alpha(0x324252, ba)
                            })
                            .rounded(px(1.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!t.click_through, |pel| {
                                pel.group_hover(rg, move |s| {
                                    s.border_color(portrait_hover_border).shadow(phs.clone())
                                })
                            })
                            .child(
                                img(im)
                                    .w(px(54.0))
                                    .h(px(30.0))
                                    .object_fit(ObjectFit::Fill),
                            ),
                    )
                })
                // Middle: Hero name + restrained dark-steel role pill + counter/synergy micro-tags
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .font_family(FONT_UI)
                                        .text_size(px(11.5))
                                        .line_height(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_ivory)
                                        .truncate()
                                        .child(SharedString::from(h_name)),
                                )
                                .child(
                                    div()
                                        .px(px(4.5))
                                        .h(px(14.0))
                                        .rounded(px(1.5))
                                        .bg(hex_alpha(0x131C26, ca))
                                        .border_1()
                                        .border_color(hex_alpha(0x2B3A49, ba))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .font_family(FONT_UI)
                                                .text_size(px(9.5))
                                                .line_height(px(11.0))
                                                .text_color(t.text_sand)
                                                .child(SharedString::from(role_str)),
                                        ),
                                ),
                        )
                        .when(!rec.reasons.is_empty(), |el| {
                            el.child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_x(px(3.5))
                                    .gap_y(px(2.0))
                                    .children(rec.reasons.iter().take(3).map(|r| {
                                        let chip_col = reason_chip_color(r, lang, t);
                                        div()
                                            .px(px(4.0))
                                            .h(px(13.5))
                                            .rounded(px(1.5))
                                            .bg(hex_alpha(0x101820, ca))
                                            .flex()
                                            .items_center()
                                            .flex_shrink_0()
                                            .max_w_full()
                                            .child(
                                                div()
                                                    .font_family(FONT_UI)
                                                    .text_size(px(9.5))
                                                    .line_height(px(11.0))
                                                    .text_color(chip_col)
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .child(SharedString::from(r.clone())),
                                            )
                                    })),
                            )
                        }),
                )
                // Right numeric column (`tnum` champagne-gold delta + cool silver win rate)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .justify_center()
                        .flex_shrink_0()
                        .child(
                            div()
                                .font_family(FONT_NUM)
                                .font_features(tnum_features())
                                .text_size(px(12.0))
                                .line_height(px(14.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(delta_col)
                                .child(SharedString::from(format!("{:+.1}%", rec.delta_pct))),
                        )
                        .child(
                            div()
                                .font_family(FONT_NUM)
                                .font_features(tnum_features())
                                .text_size(px(9.5))
                                .line_height(px(11.5))
                                .text_color(t.text_ash)
                                .child(SharedString::from(format!("{:.1}%", rec.win_prob * 100.0))),
                        ),
                ),
        )
        // Clean recessed steel comfort star toggle
        .child(star_btn)
        .into_any_element()
}

fn render_cm_24_step_rail(draft: &DraftState, lang: Language, t: &PanoramaTheme) -> AnyElement {
    let done = draft.total_picks_and_bans();
    let ba = t.alphas.border_alpha;
    let ca = t.alphas.card_alpha;

    let mut cells = div()
        .flex_1()
        .min_w(px(0.0))
        .h(px(14.0))
        .flex()
        .items_center()
        .gap(px(1.5));

    for (i, step) in CM_SEQUENCE_24.iter().enumerate() {
        // Phase visual separator between Phase 1->2 (idx 9) and Phase 2->3 (idx 18)
        if i == 9 || i == 18 {
            cells = cells.child(
                div()
                    .w(px(1.0))
                    .h(px(10.0))
                    .mx(px(1.0))
                    .flex_shrink_0()
                    .bg(hex_alpha(0x3B4E62, ba)),
            );
        }

        let side = if step.is_first_pick {
            draft.first_pick_side
        } else {
            draft.first_pick_side.opposite()
        };
        let is_current = i == done;
        let is_done = i < done;
        let is_pick = step.action == DraftAction::Pick;

        let fill_col = if is_current {
            t.accent_gold_coin
        } else if is_done {
            match side {
                Side::Radiant => hex_alpha(0x23754A, ca),
                Side::Dire => hex_alpha(0x882925, ca),
            }
        } else {
            hex_alpha(0x070B10, ca)
        };

        let rim_col = if is_current {
            hex_alpha(0xFFF0BE, ba)
        } else if is_done {
            match side {
                Side::Radiant => hex_alpha(0x36B570, ba * 0.82),
                Side::Dire => hex_alpha(0xC9413A, ba * 0.82),
            }
        } else {
            rgba_scaled(0x2A374670, ba)
        };

        let cell_h = if is_current {
            12.0
        } else if is_pick {
            10.0
        } else {
            7.0
        };

        cells = cells.child(
            div()
                .flex_1()
                .min_w(px(4.0))
                .h(px(cell_h))
                .rounded(px(1.0))
                .bg(fill_col)
                .border_1()
                .border_color(rim_col),
        );
    }

    let step_text = if let Some(turn) = draft.current_turn() {
        let act_label = match turn.action {
            DraftAction::Pick => tr(lang, UiKey::DraftPickAction),
            DraftAction::Ban => tr(lang, UiKey::DraftBanAction),
        };
        if let Some(step_num) = turn.step_num {
            format_cm_step_label(lang, step_num, turn.side.label(lang), act_label)
        } else {
            format!("{} {}", turn.side.label(lang), act_label)
        }
    } else {
        format_cm_step_label(lang, 24, "", "")
    };

    div()
        .w_full()
        .h(px(15.0))
        .mt(px(2.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(cells)
        .child(
            div()
                .flex_shrink_0()
                .font_family(FONT_NUM)
                .font_features(tnum_features())
                .text_size(px(10.0))
                .line_height(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(t.accent_gold_coin)
                .child(SharedString::from(step_text)),
        )
        .into_any_element()
}

fn render_draft_search_modal<F>(
    props: &DraftViewProps<'_>,
    base_theme: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let t = base_theme.for_popover();
    let lang = props.lang;
    let ba = t.alphas.border_alpha;
    let d_bg = dispatch.clone();
    let d_x = dispatch.clone();

    let mut hit_list = div().w_full().flex().flex_col().gap(px(4.0));
    if props.search_hits.is_empty() {
        hit_list = hit_list.child(
            div()
                .w_full()
                .h(px(48.0))
                .bg(t.well_obsidian)
                .border_1()
                .border_color(hex_alpha(0x263442, ba))
                .shadow(t.well_inset_shadow())
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(11.5))
                        .text_color(t.text_ash)
                        .child(SharedString::from(tr(lang, UiKey::DraftNoMatches))),
                ),
        );
    } else {
        for (idx, hit) in props.search_hits.iter().take(5).enumerate() {
            let selected = idx == props.selected_hit_idx;
            let hid = hit.hero_id;
            let d_sel = dispatch.clone();
            let h_name = props
                .db
                .hero(hid)
                .map(|h| h.localized_name(lang))
                .unwrap_or_else(|| hit.en.clone());

            let row_face = div()
                .w_full()
                .h_full()
                .px(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .when_some(props.assets.hero_portrait(hid), |el, im| {
                    el.child(
                        div()
                            .w(px(50.0))
                            .h(px(29.0))
                            .p(px(1.0))
                            .bg(t.socket_frame_black)
                            .border_1()
                            .border_color(if selected {
                                t.accent_gold_coin
                            } else {
                                hex_alpha(0x2E3F50, ba)
                            })
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                img(im)
                                    .w(px(48.0))
                                    .h(px(27.0))
                                    .object_fit(ObjectFit::Fill),
                            ),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .font_family(FONT_UI)
                        .text_size(px(12.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected {
                            t.accent_gold_coin
                        } else {
                            t.text_ivory
                        })
                        .truncate()
                        .child(SharedString::from(h_name)),
                )
                .when(selected, |el| {
                    el.child(diamond_emblem(7.0, t.accent_gold_coin))
                })
                .into_any_element();

            hit_list = hit_list.child(panorama_bevel_control(
                SharedString::from(format!("bp-search-hit-{idx}")),
                BevelSpec::new(
                    px(38.0),
                    if selected {
                        BevelTone::RivetedBronzeActive
                    } else {
                        BevelTone::DarkSlate
                    },
                )
                .active(selected),
                &t,
                row_face,
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_sel(DraftUiAction::SelectSearchHit(hid), w, cx);
                }),
            ));
        }
    }

    let search_bar = div()
        .w_full()
        .h(px(32.0))
        .px(px(8.0))
        .bg(t.well_obsidian)
        .border_1()
        .border_color(t.accent_gold_crown)
        .rounded(px(1.0))
        .shadow(t.well_inset_shadow())
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(topbar_icon(TopbarIcon::Search, t.accent_gold_crown))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .font_family(FONT_UI)
                .text_size(px(12.5))
                .text_color(t.text_ivory)
                .child(
                    Input::new(props.draft_search_input)
                        .appearance(false)
                        .cleanable(true),
                ),
        )
        .child(panorama_bevel_control(
            "bp-search-close",
            BevelSpec::new(px(22.0), BevelTone::Danger).width(px(22.0)),
            &t,
            topbar_icon(TopbarIcon::Close, t.text_sand),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_x(DraftUiAction::CloseSearch, w, cx);
            }),
        ));

    let top_inset = if !props.gsi_opt_present && !props.gsi_connected {
        62.0
    } else {
        28.0
    };

    div()
        .id("bp-search-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x050408A8))
        .pt(px(top_inset))
        .px(px(10.0))
        .flex()
        .flex_col()
        .items_center()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            d_bg(DraftUiAction::CloseSearch, w, cx);
        })
        .child(
            div()
                .relative()
                .w(px(420.0))
                .max_w_full()
                .p(px(2.0))
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .relative()
                        .w_full()
                        .bg(t.popover_surface())
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(wood_stage_backdrop(t))
                        .child(search_bar)
                        .child(hit_list),
                )
                .child(outer_shell_molding_overlay(t))
                .with_animation(
                    "bp-search-modal-enter",
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
        .into_any_element()
}

pub fn render_draft_body<F>(
    props: &DraftViewProps<'_>,
    theme: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let draft = props.draft;
    let report = props.report;
    let t = theme;
    let ba = t.alphas.border_alpha;
    let ca = t.alphas.card_alpha;

    let d_mode_ap = dispatch.clone();
    let d_mode_cm = dispatch.clone();
    let d_side = dispatch.clone();
    let d_reset = dispatch.clone();
    let d_copy = dispatch.clone();
    let d_pick_tab = dispatch.clone();
    let d_ban_tab = dispatch.clone();
    let d_comfort = dispatch.clone();

    // 1. Tactical Control Sub-Bar (28.0 DIP)
    let is_ap = draft.mode == DraftMode::AllPick;
    let persp = draft.perspective_side();

    let mode_well = div()
        .h(px(24.0))
        .p(px(1.5))
        .bg(t.well_obsidian)
        .border_1()
        .border_color(hex_alpha(0x283440, ba))
        .rounded(px(1.5))
        .shadow(t.well_inset_shadow())
        .flex()
        .items_center()
        .gap(px(2.0))
        .child(panorama_bevel_control(
            "bp-mode-ap",
            BevelSpec::new(
                px(19.0),
                if is_ap {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .active(is_ap),
            t,
            div()
                .px(px(6.5))
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(if is_ap {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if is_ap { t.text_ivory } else { t.text_sand })
                .child(SharedString::from(tr(lang, UiKey::DraftModeAp)))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                if !is_ap {
                    d_mode_ap(DraftUiAction::ToggleDraftMode, w, cx);
                }
            }),
        ))
        .child(panorama_bevel_control(
            "bp-mode-cm",
            BevelSpec::new(
                px(19.0),
                if !is_ap {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .active(!is_ap),
            t,
            div()
                .px(px(6.5))
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(if !is_ap {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if !is_ap { t.text_ivory } else { t.text_sand })
                .child(SharedString::from(tr(lang, UiKey::DraftModeCm)))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                if is_ap {
                    d_mode_cm(DraftUiAction::ToggleDraftMode, w, cx);
                }
            }),
        ));

    let persp_dot_col = match persp {
        Side::Radiant => t.radiant_green,
        Side::Dire => t.dire_crimson,
    };
    let persp_btn = panorama_bevel_control(
        "bp-side-switch",
        BevelSpec::new(
            px(24.0),
            match persp {
                Side::Radiant => BevelTone::OwnedEmerald,
                Side::Dire => BevelTone::DangerCrimson,
            },
        )
        .active(true),
        t,
        div()
            .px(px(7.0))
            .flex()
            .items_center()
            .gap(px(4.5))
            .child(
                div()
                    .w(px(5.0))
                    .h(px(5.0))
                    .rounded(px(2.5))
                    .bg(persp_dot_col)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_ivory)
                    .child(SharedString::from(persp.label(lang))),
            )
            .child(cycle_arrow_icon(10.0, true, t.text_sand))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_side(DraftUiAction::SwitchPerspective, w, cx);
        }),
    );

    let reset_btn = panorama_bevel_control(
        "bp-reset",
        BevelSpec::new(px(24.0), BevelTone::Danger),
        t,
        div()
            .px(px(8.0))
            .font_family(FONT_UI)
            .text_size(px(10.5))
            .line_height(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.text_ivory)
            .child(SharedString::from(tr(lang, UiKey::ResetShort)))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_reset(DraftUiAction::ResetDraft, w, cx);
        }),
    );

    let meta_bar = div()
        .w_full()
        .h(px(28.0))
        .flex_shrink_0()
        .px(px(CONTENT_PAD_X_DIP + 2.0))
        .border_b_1()
        .border_color(rgba_scaled(0x2C3B4B80, ba))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(5.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(mode_well)
                .child(persp_btn),
        )
        .child(reset_btn);

    // Main scrollable Draft stage (zero nested inner scroll boxes)
    let mut scroll_col = div()
        .id("bp-scroll-body")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .px(px(CONTENT_PAD_X_DIP + 2.0))
        .py(px(3.0))
        .flex()
        .flex_col()
        .gap(px(3.5))
        .font_family(FONT_UI);

    // 2. Conditional GSI Launch Option Helper Bar (26.0 DIP)
    if !props.gsi_opt_present && !props.gsi_connected {
        let copy_btn = panorama_bevel_control(
            "bp-copy-gsi",
            BevelSpec::new(
                px(20.0),
                if props.gsi_opt_copied {
                    BevelTone::OwnedEmerald
                } else {
                    BevelTone::BuyableGold
                },
            )
            .active(true),
            t,
            div()
                .px(px(6.5))
                .flex()
                .items_center()
                .gap(px(3.5))
                .child(if props.gsi_opt_copied {
                    checkmark_icon(10.0, t.text_emerald_bright)
                } else {
                    copy_icon(10.0, t.accent_gold_coin)
                })
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.0))
                        .line_height(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_ivory)
                        .child(SharedString::from(tr(
                            lang,
                            if props.gsi_opt_copied {
                                UiKey::DraftCopiedBtn
                            } else {
                                UiKey::DraftCopyBtn
                            },
                        ))),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_copy(DraftUiAction::CopyGsiOption, w, cx);
            }),
        );

        scroll_col = scroll_col.child(
            div()
                .w_full()
                .h(px(26.0))
                .px(px(7.0))
                .rounded(px(1.5))
                .bg(t.well_obsidian)
                .border_1()
                .border_color(t.accent_gold_rim)
                .shadow(t.well_inset_shadow())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .font_family(FONT_UI)
                                .text_size(px(10.0))
                                .line_height(px(12.0))
                                .text_color(t.text_sand)
                                .flex_shrink_0()
                                .child(SharedString::from(tr(lang, UiKey::DraftGsiOptPrefix))),
                        )
                        .child(
                            div()
                                .px(px(5.0))
                                .h(px(17.0))
                                .rounded(px(1.0))
                                .bg(hex_alpha(0x111A24, ca))
                                .border_1()
                                .border_color(hex_alpha(0x324558, ba))
                                .flex()
                                .items_center()
                                .truncate()
                                .child(
                                    div()
                                        .font_family(FONT_NUM)
                                        .text_size(px(10.0))
                                        .line_height(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.accent_gold_coin)
                                        .child(SharedString::from(GSI_LAUNCH_OPTION)),
                                ),
                        ),
                )
                .child(copy_btn),
        );
    }

    // 3. Radiant / Dire Faceted Gemstone Win-Rate Energy Trough + CM 24-Step Sequence Rail
    let rad_pct = (report.balance.radiant_win_prob * 100.0).clamp(5.0, 95.0) as f32;
    let balance_track = faceted_gem_winrate_bar(rad_pct, *t);

    let mut balance_box = div()
        .w_full()
        .px(px(7.0))
        .py(px(5.0))
        .bg(t.kit_compact_band())
        .border_t_1()
        .border_b_1()
        .border_color(rgba_scaled(0x2B3B4B75, ba))
        .flex()
        .flex_col()
        .gap(px(3.5))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_emerald_bright)
                        .child(SharedString::from(format!(
                            "{} {:.1}%",
                            Side::Radiant.label(lang),
                            report.balance.radiant_win_prob * 100.0
                        ))),
                )
                .child(
                    div()
                        .font_family(FONT_DISPLAY)
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_sand)
                        .child(SharedString::from(tr(lang, UiKey::DraftBalance))),
                )
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_dire_red)
                        .child(SharedString::from(format!(
                            "{:.1}% {}",
                            report.balance.dire_win_prob * 100.0,
                            Side::Dire.label(lang)
                        ))),
                ),
        )
        .child(balance_track);

    if draft.mode == DraftMode::CaptainsMode {
        balance_box = balance_box.child(render_cm_24_step_rail(draft, lang, t));
    } else if draft.total_picks_and_bans() == 0 && !props.gsi_connected {
        balance_box = balance_box.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.0))
                        .line_height(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_sand)
                        .truncate()
                        .child(SharedString::from(tr(lang, UiKey::DraftBalanceWaiting))),
                )
                .when_some(draft.current_turn(), |el, turn| {
                    let act_label = match turn.action {
                        DraftAction::Pick => tr(lang, UiKey::DraftPickAction),
                        DraftAction::Ban => tr(lang, UiKey::DraftBanAction),
                    };
                    el.child(
                        div()
                            .flex_shrink_0()
                            .font_family(FONT_UI)
                            .text_size(px(10.0))
                            .line_height(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent_gold_coin)
                            .child(SharedString::from(format!(
                                "{} {}",
                                turn.side.label(lang),
                                act_label
                            ))),
                    )
                }),
        );
    } else if let Some(turn) = draft.current_turn() {
        let act_label = match turn.action {
            DraftAction::Pick => tr(lang, UiKey::DraftPickAction),
            DraftAction::Ban => tr(lang, UiKey::DraftBanAction),
        };
        balance_box = balance_box.child(
            div()
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.accent_gold_coin)
                .child(SharedString::from(format!(
                    "{} {}",
                    turn.side.label(lang),
                    act_label
                ))),
        );
    }
    scroll_col = scroll_col.child(balance_box);

    // 4. Radiant & Dire 5v5 Lossless 16:9 Pick Stage (2 rows x 50.0 DIP)
    let mut rad_slots = div().flex_1().min_w(px(0.0)).flex().items_center().gap(px(4.0));
    let mut dire_slots = div().flex_1().min_w(px(0.0)).flex().items_center().gap(px(4.0));
    for i in 0..5 {
        rad_slots = rad_slots.child(render_pick_slot(
            Side::Radiant,
            i,
            draft.radiant_picks[i],
            props,
            t,
            dispatch.clone(),
        ));
        dire_slots = dire_slots.child(render_pick_slot(
            Side::Dire,
            i,
            draft.dire_picks[i],
            props,
            t,
            dispatch.clone(),
        ));
    }

    // Overlay subtle perspective indicator in the outer left margin so Radiant & Dire
    // columns 1..5 stay strictly 0px aligned AND portrait #1 stays 100% unobstructed.
    let rad_row = div()
        .relative()
        .w_full()
        .flex()
        .items_center()
        .child(rad_slots)
        .when(persp == Side::Radiant, |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(-3.0))
                    .top(px(3.0))
                    .bottom(px(3.0))
                    .w(px(2.0))
                    .rounded(px(1.0))
                    .bg(t.accent_gold_crown),
            )
        });

    let dire_row = div()
        .relative()
        .w_full()
        .flex()
        .items_center()
        .child(dire_slots)
        .when(persp == Side::Dire, |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(-3.0))
                    .top(px(3.0))
                    .bottom(px(3.0))
                    .w(px(2.0))
                    .rounded(px(1.0))
                    .bg(t.accent_gold_crown),
            )
        });

    scroll_col = scroll_col.child(rad_row).child(dire_row);

    // 5. Compact Dual-Faction Ban Strip (26.0 DIP, lossless 16:9 + crimson diagonal slash)
    // In Captain's Mode, always expose all 7 ban slots per team so remaining Phase 2/3 empty `⊘`
    // ban slots remain clickable and visually balanced; in All Pick, show 5..7.
    let is_cm = draft.mode == DraftMode::CaptainsMode;
    let rad_ban_indices: Vec<usize> = (0..7)
        .filter(|&i| is_cm || i < 5 || draft.radiant_bans[i].is_some())
        .collect();
    let dire_ban_indices: Vec<usize> = (0..7)
        .filter(|&i| is_cm || i < 5 || draft.dire_bans[i].is_some())
        .collect();
    let total_ban_slots = rad_ban_indices.len() + dire_ban_indices.len();
    let (ban_w, ban_h) = if total_ban_slots <= 10 {
        (30.0, 17.0)
    } else if total_ban_slots <= 12 {
        (28.0, 16.0)
    } else {
        (25.0, 14.0)
    };

    let mut rad_bans_group = div().flex().items_center().gap(px(2.5));
    for i in rad_ban_indices {
        rad_bans_group = rad_bans_group.child(render_ban_chip(
            Side::Radiant,
            i,
            draft.radiant_bans[i],
            ban_w,
            ban_h,
            props,
            t,
            dispatch.clone(),
        ));
    }

    let mut dire_bans_group = div().flex().items_center().gap(px(2.5));
    for i in dire_ban_indices {
        dire_bans_group = dire_bans_group.child(render_ban_chip(
            Side::Dire,
            i,
            draft.dire_bans[i],
            ban_w,
            ban_h,
            props,
            t,
            dispatch.clone(),
        ));
    }

    let bans_bar = div()
        .w_full()
        .h(px(26.0))
        .px(px(6.0))
        .bg(t.well_obsidian)
        .border_1()
        .border_color(hex_alpha(0x222E3A, ba))
        .rounded(px(1.5))
        .shadow(t.well_inset_shadow())
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(rad_bans_group)
        .child(
            div()
                .flex_shrink_0()
                .px(px(3.0))
                .font_family(FONT_DISPLAY)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_sand)
                .child(SharedString::from(tr(lang, UiKey::DraftBansLabel))),
        )
        .child(dire_bans_group);
    scroll_col = scroll_col.child(bans_bar);

    // 6. 6-Role Filter Rail + Comfort Filter Toggle (26.0 DIP)
    let auto_role = draft.role_filter.is_none();
    let d_auto_r = dispatch.clone();

    let mut role_well = div()
        .flex_1()
        .min_w(px(0.0))
        .h(px(26.0))
        .p(px(1.5))
        .bg(t.well_obsidian)
        .border_1()
        .border_color(hex_alpha(0x253240, ba))
        .rounded(px(1.5))
        .shadow(t.well_inset_shadow())
        .flex()
        .items_center()
        .gap(px(2.0))
        .child(panorama_bevel_control(
            "bp-role-auto",
            BevelSpec::new(
                px(21.0),
                if auto_role {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .active(auto_role)
            .flex_1(),
            t,
            div()
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(if auto_role {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if auto_role { t.text_ivory } else { t.text_sand })
                .truncate()
                .child(SharedString::from(tr(lang, UiKey::DraftAutoRole)))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_auto_r(DraftUiAction::SetRoleFilter(None), w, cx);
            }),
        ));

    for pos in 0..5 {
        let active = draft.role_filter == Some(pos);
        let d_pos = dispatch.clone();
        role_well = role_well.child(panorama_bevel_control(
            SharedString::from(format!("bp-role-{pos}")),
            BevelSpec::new(
                px(21.0),
                if active {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .active(active)
            .flex_1(),
            t,
            div()
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(if active {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { t.text_ivory } else { t.text_sand })
                .truncate()
                .child(SharedString::from(role_name_i18n(pos, lang)))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_pos(DraftUiAction::SetRoleFilter(Some(pos)), w, cx);
            }),
        ));
    }

    let comfort_btn = panorama_bevel_control(
        "bp-comfort-toggle",
        BevelSpec::new(
            px(26.0),
            if draft.comfort_only {
                BevelTone::BuyableGold
            } else {
                BevelTone::DarkSlate
            },
        )
        .active(draft.comfort_only),
        t,
        div()
            .px(px(7.5))
            .flex()
            .items_center()
            .gap(px(3.5))
            .child(star_icon(
                10.0,
                draft.comfort_only,
                if draft.comfort_only {
                    t.accent_gold_coin
                } else {
                    t.text_sand
                },
            ))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(12.0))
                    .font_weight(if draft.comfort_only {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if draft.comfort_only {
                        t.accent_gold_coin
                    } else {
                        t.text_ivory
                    })
                    .child(SharedString::from(tr(lang, UiKey::DraftComfortOnly))),
            )
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_comfort(DraftUiAction::ToggleComfortOnly, w, cx);
        }),
    );

    scroll_col = scroll_col.child(
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(role_well)
            .child(comfort_btn),
    );

    // 7. Conditional Missing Role Gaps Alert Strip (22.0 DIP, symmetrically fading dark-amber/slate trough)
    if !report.role_gaps.is_empty() {
        let fade_mid = rgba_scaled(0x281A18A4, ca);
        let fade_edge = rgba_scaled(0x281A1800, ca);
        scroll_col = scroll_col.child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(fading_hairline_divider(*t))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(21.0))
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .child(
                                    div()
                                        .w(gpui::relative(0.5))
                                        .h_full()
                                        .bg(linear_gradient(
                                            90.0,
                                            linear_color_stop(fade_edge, 0.0),
                                            linear_color_stop(fade_mid, 1.0),
                                        )),
                                )
                                .child(
                                    div()
                                        .w(gpui::relative(0.5))
                                        .h_full()
                                        .bg(linear_gradient(
                                            90.0,
                                            linear_color_stop(fade_mid, 0.0),
                                            linear_color_stop(fade_edge, 1.0),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .px(px(10.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(12.0))
                                .children(report.role_gaps.iter().take(4).map(|g| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .flex_shrink_0()
                                        .child(diamond_emblem(
                                            5.5,
                                            hex_alpha(0xC97A57, t.alphas.foreground_alpha),
                                        ))
                                        .child(
                                            div()
                                                .font_family(FONT_UI)
                                                .text_size(px(10.0))
                                                .line_height(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(hex_alpha(
                                                    0xDECBC0,
                                                    t.alphas.foreground_alpha,
                                                ))
                                                .child(SharedString::from(g.clone())),
                                        )
                                })),
                        ),
                )
                .child(fading_hairline_divider(*t)),
        );
    }

    // 8. Pick / Ban Recommendations Tab Switch (24.0 DIP) + Borderless Recessed Top-5 Well
    let is_pick_tab = props.rec_tab == DraftAction::Pick;
    scroll_col = scroll_col.child(
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(panorama_bevel_control(
                "bp-tab-pick",
                BevelSpec::new(
                    px(24.0),
                    if is_pick_tab {
                        BevelTone::RivetedBronzeActive
                    } else {
                        BevelTone::DarkIron
                    },
                )
                .active(is_pick_tab)
                .flex_1(),
                t,
                div()
                    .font_family(FONT_DISPLAY)
                    .text_size(px(11.0))
                    .line_height(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_pick_tab {
                        t.text_ivory
                    } else {
                        t.text_sand
                    })
                    .child(SharedString::from(tr(lang, UiKey::PickRecs)))
                    .into_any_element(),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_pick_tab(DraftUiAction::SetRecTab(DraftAction::Pick), w, cx);
                }),
            ))
            .child(panorama_bevel_control(
                "bp-tab-ban",
                BevelSpec::new(
                    px(24.0),
                    if !is_pick_tab {
                        BevelTone::DangerCrimson
                    } else {
                        BevelTone::DarkIron
                    },
                )
                .active(!is_pick_tab)
                .flex_1(),
                t,
                div()
                    .font_family(FONT_DISPLAY)
                    .text_size(px(11.0))
                    .line_height(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if !is_pick_tab {
                        t.text_ivory
                    } else {
                        t.text_sand
                    })
                    .child(SharedString::from(tr(lang, UiKey::BanRecs)))
                    .into_any_element(),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_ban_tab(DraftUiAction::SetRecTab(DraftAction::Ban), w, cx);
                }),
            )),
    );

    let active_list: &[Recommendation] = if is_pick_tab {
        &report.recommendations
    } else {
        &report.ban_recommendations
    };

    // Borderless recessed cold obsidian slate well with fading steel hairline dividers
    let mut cards_well = div()
        .w_full()
        .bg(t.well_obsidian)
        .shadow(t.well_inset_shadow())
        .border_t_1()
        .border_color(rgba_scaled(0x04070BE8, ba))
        .flex()
        .flex_col();
    if active_list.is_empty() {
        cards_well = cards_well.child(
            div()
                .w_full()
                .h(px(72.0))
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(t.text_ash)
                        .text_center()
                        .child(SharedString::from(tr(lang, UiKey::DraftNoMatches))),
                ),
        );
    } else {
        for (idx, rec) in active_list.iter().take(5).enumerate() {
            if idx > 0 {
                cards_well = cards_well.child(fading_hairline_divider(*t));
            }
            cards_well = cards_well.child(render_rec_card(
                idx,
                rec,
                props.rec_tab,
                props,
                t,
                dispatch.clone(),
            ));
        }
    }
    cards_well = cards_well.child(
        div()
            .w_full()
            .h(px(1.0))
            .bg(rgba_scaled(0x2B3B4B58, ba)),
    );
    scroll_col = scroll_col.child(cards_well);

    let mut root = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .child(meta_bar)
        .child(scroll_col);

    // 9. Unified High-Occlusion IME Hero Search Modal (`>= 0.96`)
    if props.search_active {
        root = root.child(render_draft_search_modal(props, t, dispatch));
    }

    root.into_any_element()
}
