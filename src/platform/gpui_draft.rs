//! Mode 1 (Ranked Draft BP) GPUI view — Obsidian Iron & Bronze.
//!
//! Full 100% parity with all 12 Mode 1 BP features:
//! AP/CM toggle, 24-step CM tracker, live Radiant/Dire win balance bar, clickable 5v5 picks
//! & bans (left-click search / right-click clear), role & comfort filters, Pick/Ban rec cards
//! with comfort star toggle, missing role gaps, GSI launch option copy pill, and IME hero search.
//! Zero bare CJK strings (all localized via `crate::core::i18n`); zero Emoji (vector SVG only).

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{
    div, img, prelude::FluentBuilder, px, rgba, AnyElement, App, Div, Entity, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use crate::core::engine::{DraftReport, Recommendation};
use crate::core::i18n::{role_name_i18n, tr, Language, UiKey};
use crate::core::model::{DraftAction, DraftMode, DraftState, HeroDb, Side, SlotTarget, SyncSource};
use crate::core::search::SearchHit;
use crate::core::ui_nav::{HoverTone, GSI_LAUNCH_OPTION};
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_theme::{
    forged_interactive, icons, section_eyebrow, svg_icon, ForgedPalette, FONT_SANS, FONT_SERIF,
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

fn sync_badge_text(lang: Language, src: SyncSource) -> &'static str {
    match src {
        SyncSource::GsiSpectator => tr(lang, UiKey::StatusSpectator),
        SyncSource::GsiPlayer => tr(lang, UiKey::StatusGsiLive),
        SyncSource::VisionAuto => tr(lang, UiKey::StatusVisionLive),
        SyncSource::Waiting => tr(lang, UiKey::StatusWaitingGsi),
    }
}

fn render_pick_slot<F>(
    side: Side,
    idx: usize,
    hero_id: Option<u16>,
    props: &DraftViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let target = match side {
        Side::Radiant => SlotTarget::RadiantPick(idx),
        Side::Dire => SlotTarget::DirePick(idx),
    };
    let is_active = props.active_slot == Some(target);
    let side_border = match side {
        Side::Radiant => p.radiant_green,
        Side::Dire => p.dire_red,
    };
    let d_open = dispatch.clone();
    let d_clear = dispatch.clone();

    let name_str = hero_id
        .and_then(|id| props.db.hero(id))
        .map(|h| h.localized_name(props.lang))
        .unwrap_or_else(|| format!("#{}", idx + 1));

    let mut slot = forged_interactive(
        SharedString::from(format!("bp-slot-{side:?}-{idx}")),
        if is_active {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_open(DraftUiAction::OpenSlotSearch(target), w, cx),
    )
    .flex_1()
    .min_w(px(0.0))
    .h(px(46.0))
    .p(px(2.0))
    .rounded(px(2.0))
    .bg(if hero_id.is_some() {
        p.bg_card
    } else {
        p.bg_recessed
    })
    .border_1()
    .border_color(if is_active {
        p.gold_bright
    } else if hero_id.is_some() {
        side_border
    } else {
        p.bronze_hairline
    })
    .flex()
    .flex_col()
    .items_center()
    .justify_between()
    .on_mouse_down(MouseButton::Right, move |_, w, cx| {
        d_clear(DraftUiAction::ClearSlot(target), w, cx);
    });

    if let Some(im) = hero_id.and_then(|id| props.assets.hero_portrait(id)) {
        slot = slot.child(img(im).w_full().h(px(28.0)).rounded(px(1.5)));
    } else {
        slot = slot.child(
            div()
                .w_full()
                .h(px(28.0))
                .bg(p.bg_well)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(p.text_dim)
                .child("+"),
        );
    }

    slot = slot.child(
        div()
            .w_full()
            .text_size(px(8.5))
            .text_color(if hero_id.is_some() {
                p.text_warm
            } else {
                p.text_dim
            })
            .truncate()
            .child(SharedString::from(name_str)),
    );

    div().flex_1().min_w(px(0.0)).child(slot)
}

fn render_ban_chip<F>(
    side: Side,
    idx: usize,
    hero_id: Option<u16>,
    props: &DraftViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let target = match side {
        Side::Radiant => SlotTarget::RadiantBan(idx),
        Side::Dire => SlotTarget::DireBan(idx),
    };
    let is_active = props.active_slot == Some(target);
    let d_open = dispatch.clone();
    let d_clear = dispatch.clone();

    let chip = forged_interactive(
        SharedString::from(format!("bp-ban-{side:?}-{idx}")),
        if is_active {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_open(DraftUiAction::OpenSlotSearch(target), w, cx),
    )
    .w(px(26.0))
    .h(px(18.0))
    .rounded(px(2.0))
    .bg(p.bg_recessed)
    .border_1()
    .border_color(if is_active {
        p.gold_bright
    } else if hero_id.is_some() {
        p.dire_red
    } else {
        p.bronze_hairline
    })
    .overflow_hidden()
    .flex()
    .items_center()
    .justify_center()
    .on_mouse_down(MouseButton::Right, move |_, w, cx| {
        d_clear(DraftUiAction::ClearSlot(target), w, cx);
    })
    .when_some(
        hero_id.and_then(|id| props.assets.hero_portrait(id)),
        |el, im| el.child(img(im).size_full()),
    )
    .when(hero_id.is_none(), |el| {
        el.child(svg_icon(icons::BAN, 9.0, p.text_dim))
    });

    div().child(chip)
}

fn render_rec_card<F>(
    idx: usize,
    rec: &Recommendation,
    action: DraftAction,
    props: &DraftViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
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

    let d_apply = dispatch.clone();
    let d_star = dispatch.clone();

    let delta_col = if rec.delta_pct >= 1.5 {
        p.gold_bright
    } else if rec.delta_pct >= 0.0 {
        p.radiant_green
    } else {
        p.dire_red
    };

    div()
        .w_full()
        .p(px(6.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(if idx == 0 {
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
                SharedString::from(format!("bp-rec-{action:?}-{idx}")),
                HoverTone::CardRow,
                p,
                move |_, w, cx| d_apply(DraftUiAction::ApplyRecommendation(hid, action), w, cx),
            )
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .items_center()
            .gap(px(7.0))
            .when_some(props.assets.hero_portrait(rec.hero_id), |el, im| {
                el.child(
                    img(im)
                        .w(px(46.0))
                        .h(px(26.0))
                        .rounded(px(2.0))
                        .flex_shrink_0(),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text_ivory)
                                    .truncate()
                                    .child(SharedString::from(h_name)),
                            )
                            .child(
                                div()
                                    .px(px(4.0))
                                    .py(px(0.5))
                                    .rounded(px(2.0))
                                    .bg(p.bg_recessed)
                                    .border_1()
                                    .border_color(p.bronze_hairline)
                                    .text_size(px(8.8))
                                    .text_color(p.text_muted)
                                    .flex_shrink_0()
                                    .child(SharedString::from(role_str)),
                            ),
                    )
                    .when(!rec.reasons.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(3.0))
                                .children(rec.reasons.iter().take(3).map(|r| {
                                    div()
                                        .px(px(4.0))
                                        .py(px(0.5))
                                        .rounded(px(2.0))
                                        .bg(p.bg_recessed)
                                        .text_size(px(8.8))
                                        .text_color(p.text_muted)
                                        .truncate()
                                        .max_w(px(115.0))
                                        .child(SharedString::from(r.clone()))
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(delta_col)
                            .child(SharedString::from(format!("{:+.1}%", rec.delta_pct))),
                    )
                    .child(
                        div()
                            .text_size(px(9.0))
                            .text_color(p.text_dim)
                            .child(SharedString::from(format!("{:.1}%", rec.win_prob * 100.0))),
                    ),
            ),
        )
        .child(
            forged_interactive(
                SharedString::from(format!("bp-rec-star-{action:?}-{idx}")),
                if is_comfort {
                    HoverTone::Active
                } else {
                    HoverTone::Standard
                },
                p,
                move |_, w, cx| d_star(DraftUiAction::ToggleComfortHero(hid), w, cx),
            )
            .w(px(22.0))
            .h(px(22.0))
            .rounded(px(2.0))
            .bg(p.bg_recessed)
            .border_1()
            .border_color(if is_comfort {
                p.gold_bright
            } else {
                p.bronze_hairline
            })
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(svg_icon(
                if is_comfort {
                    icons::STAR_FILLED
                } else {
                    icons::STAR_OUTLINE
                },
                10.5,
                if is_comfort {
                    p.gold_bright
                } else {
                    p.text_muted
                },
            )),
        )
}

pub fn render_draft_body<F>(
    props: &DraftViewProps<'_>,
    p: &ForgedPalette,
    dispatch: F,
) -> AnyElement
where
    F: Fn(DraftUiAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let draft = props.draft;
    let report = props.report;

    let d_mode = dispatch.clone();
    let d_side = dispatch.clone();
    let d_reset = dispatch.clone();
    let d_copy = dispatch.clone();
    let d_pick_tab = dispatch.clone();
    let d_ban_tab = dispatch.clone();
    let d_comfort = dispatch.clone();

    // 1. Control & sync meta strip
    let mode_label = match draft.mode {
        DraftMode::AllPick => tr(lang, UiKey::DraftModeAp),
        DraftMode::CaptainsMode => tr(lang, UiKey::DraftModeCm),
    };
    let persp = draft.perspective_side();
    let persp_col = match persp {
        Side::Radiant => p.radiant_green,
        Side::Dire => p.dire_red,
    };

    let meta_bar = div()
        .w_full()
        .px(px(10.0))
        .py(px(5.0))
        .bg(p.bg_elevated)
        .border_b_1()
        .border_color(p.bronze_hairline)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(5.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    forged_interactive(
                        "bp-mode-toggle",
                        HoverTone::Standard,
                        p,
                        move |_, w, cx| d_mode(DraftUiAction::ToggleDraftMode, w, cx),
                    )
                    .h(px(22.0))
                    .px(px(7.0))
                    .rounded(px(2.0))
                    .bg(p.bg_recessed)
                    .border_1()
                    .border_color(p.bronze_inner)
                    .flex()
                    .items_center()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_ivory)
                    .child(SharedString::from(mode_label)),
                )
                .child(
                    forged_interactive(
                        "bp-side-switch",
                        HoverTone::Standard,
                        p,
                        move |_, w, cx| d_side(DraftUiAction::SwitchPerspective, w, cx),
                    )
                    .h(px(22.0))
                    .px(px(7.0))
                    .rounded(px(2.0))
                    .bg(match persp {
                        Side::Radiant => p.radiant_bg,
                        Side::Dire => p.dire_bg,
                    })
                    .border_1()
                    .border_color(persp_col)
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(persp_col)
                    .child(SharedString::from(persp.label(lang))),
                )
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.5))
                        .rounded(px(2.0))
                        .bg(p.bg_recessed)
                        .text_size(px(9.2))
                        .text_color(p.text_muted)
                        .child(SharedString::from(sync_badge_text(
                            lang,
                            draft.sync_source,
                        ))),
                ),
        )
        .child(
            forged_interactive("bp-reset", HoverTone::Danger, p, move |_, w, cx| {
                d_reset(DraftUiAction::ResetDraft, w, cx);
            })
            .h(px(22.0))
            .px(px(7.0))
            .rounded(px(2.0))
            .bg(p.bg_recessed)
            .border_1()
            .border_color(p.bronze_hairline)
            .flex()
            .items_center()
            .text_size(px(9.8))
            .text_color(p.text_warm)
            .child(SharedString::from(tr(lang, UiKey::ResetShort))),
        );

    // Main scrollable Draft body
    let mut scroll_col = div()
        .id("bp-scroll-body")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_y_scroll()
        .px(px(10.0))
        .py(px(6.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .font_family(FONT_SANS);

    // Optional GSI launch option helper bar when not yet configured & not connected
    if !props.gsi_opt_present && !props.gsi_connected {
        scroll_col = scroll_col.child(
            div()
                .w_full()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(2.0))
                .bg(p.gold_soft_fill)
                .border_1()
                .border_color(p.gold_plate_border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(9.5))
                        .text_color(p.text_ivory)
                        .truncate()
                        .child(SharedString::from(format!(
                            "{} {}",
                            tr(lang, UiKey::DraftGsiOptPrefix),
                            GSI_LAUNCH_OPTION
                        ))),
                )
                .child(
                    forged_interactive("bp-copy-gsi", HoverTone::Active, p, move |_, w, cx| {
                        d_copy(DraftUiAction::CopyGsiOption, w, cx);
                    })
                    .h(px(20.0))
                    .px(px(6.0))
                    .rounded(px(2.0))
                    .bg(p.gold_plate_bg)
                    .border_1()
                    .border_color(p.gold_bright)
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .text_size(px(9.5))
                    .text_color(p.text_ivory)
                    .flex_shrink_0()
                    .child(svg_icon(
                        if props.gsi_opt_copied {
                            icons::CHECK
                        } else {
                            icons::COPY
                        },
                        9.5,
                        p.gold_bright,
                    ))
                    .child(SharedString::from(tr(
                        lang,
                        if props.gsi_opt_copied {
                            UiKey::DraftCopiedBtn
                        } else {
                            UiKey::DraftCopyBtn
                        },
                    ))),
                ),
        );
    }

    // 2. Live Draft Balance Bar + Active CM step pill
    let rad_pct = (report.balance.radiant_win_prob * 100.0).clamp(5.0, 95.0) as f32;
    let dire_pct = (100.0 - rad_pct).max(5.0);

    let mut balance_box = div()
        .w_full()
        .p(px(6.0))
        .bg(p.bg_card)
        .border_1()
        .border_color(p.bronze_hairline)
        .rounded(px(2.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.radiant_green)
                        .child(SharedString::from(format!(
                            "{} {:.1}%",
                            Side::Radiant.label(lang),
                            report.balance.radiant_win_prob * 100.0
                        ))),
                )
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_family(FONT_SERIF)
                        .text_color(p.text_muted)
                        .child(SharedString::from(tr(lang, UiKey::DraftBalance))),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.dire_red)
                        .child(SharedString::from(format!(
                            "{:.1}% {}",
                            report.balance.dire_win_prob * 100.0,
                            Side::Dire.label(lang)
                        ))),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(6.0))
                .rounded(px(1.5))
                .bg(p.bg_recessed)
                .overflow_hidden()
                .flex()
                .child(div().h_full().w(gpui::relative(rad_pct / 100.0)).bg(p.radiant_green))
                .child(div().h_full().w(gpui::relative(dire_pct / 100.0)).bg(p.dire_red)),
        );

    if let Some(turn) = draft.current_turn() {
        let act_label = match turn.action {
            DraftAction::Pick => tr(lang, UiKey::DraftPickAction),
            DraftAction::Ban => tr(lang, UiKey::DraftBanAction),
        };
        let step_text = if let Some(step_num) = turn.step_num {
            format!(
                "{} #{}/24 · {} {}",
                tr(lang, UiKey::DraftStepPrefix),
                step_num,
                turn.side.label(lang),
                act_label
            )
        } else {
            format!("{} {}", turn.side.label(lang), act_label)
        };
        balance_box = balance_box.child(
            div()
                .text_size(px(9.5))
                .text_color(p.gold_bright)
                .child(SharedString::from(step_text)),
        );
    }
    scroll_col = scroll_col.child(balance_box);

    // 3. Radiant & Dire 5-Pick Rows
    let mut rad_row = div().w_full().flex().items_center().gap(px(4.0));
    let mut dire_row = div().w_full().flex().items_center().gap(px(4.0));
    for i in 0..5 {
        rad_row = rad_row.child(render_pick_slot(
            Side::Radiant,
            i,
            draft.radiant_picks[i],
            props,
            p,
            dispatch.clone(),
        ));
        dire_row = dire_row.child(render_pick_slot(
            Side::Dire,
            i,
            draft.dire_picks[i],
            props,
            p,
            dispatch.clone(),
        ));
    }
    scroll_col = scroll_col.child(rad_row).child(dire_row);

    // 4. Compact Radiant & Dire Bans Row
    let mut bans_bar = div()
        .w_full()
        .px(px(6.0))
        .py(px(4.0))
        .bg(p.bg_recessed)
        .border_1()
        .border_color(p.bronze_hairline)
        .rounded(px(2.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(9.2))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_muted)
                .flex_shrink_0()
                .child(SharedString::from(tr(lang, UiKey::DraftBansLabel))),
        );

    let mut ban_chips = div().flex().items_center().gap(px(3.0)).overflow_hidden();
    for i in 0..7 {
        if i < 5 || draft.radiant_bans[i].is_some() {
            ban_chips = ban_chips.child(render_ban_chip(
                Side::Radiant,
                i,
                draft.radiant_bans[i],
                props,
                p,
                dispatch.clone(),
            ));
        }
    }
    ban_chips = ban_chips.child(div().w(px(1.0)).h(px(14.0)).bg(p.bronze_hairline));
    for i in 0..7 {
        if i < 5 || draft.dire_bans[i].is_some() {
            ban_chips = ban_chips.child(render_ban_chip(
                Side::Dire,
                i,
                draft.dire_bans[i],
                props,
                p,
                dispatch.clone(),
            ));
        }
    }
    bans_bar = bans_bar.child(ban_chips);
    scroll_col = scroll_col.child(bans_bar);

    // 5. Role Filter + Comfort Filter bar
    let mut filter_bar = div().w_full().flex().items_center().gap(px(3.0));
    let auto_role = draft.role_filter.is_none();
    let d_auto_r = dispatch.clone();
    filter_bar = filter_bar.child(
        forged_interactive(
            "bp-role-auto",
            if auto_role {
                HoverTone::Active
            } else {
                HoverTone::Standard
            },
            p,
            move |_, w, cx| d_auto_r(DraftUiAction::SetRoleFilter(None), w, cx),
        )
        .h(px(21.0))
        .px(px(6.0))
        .rounded(px(2.0))
        .bg(if auto_role {
            p.gold_plate_bg
        } else {
            p.bg_recessed
        })
        .border_1()
        .border_color(if auto_role {
            p.gold_plate_border
        } else {
            p.bronze_hairline
        })
        .flex()
        .items_center()
        .text_size(px(9.5))
        .text_color(if auto_role { p.text_ivory } else { p.text_muted })
        .child(SharedString::from(tr(lang, UiKey::DraftAutoRole))),
    );

    for pos in 0..5 {
        let active = draft.role_filter == Some(pos);
        let d_pos = dispatch.clone();
        filter_bar = filter_bar.child(
            forged_interactive(
                SharedString::from(format!("bp-role-{pos}")),
                if active {
                    HoverTone::Active
                } else {
                    HoverTone::Standard
                },
                p,
                move |_, w, cx| d_pos(DraftUiAction::SetRoleFilter(Some(pos)), w, cx),
            )
            .flex_1()
            .h(px(21.0))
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
            .text_size(px(9.2))
            .text_color(if active { p.text_ivory } else { p.text_muted })
            .child(SharedString::from(role_name_i18n(pos, lang))),
        );
    }

    filter_bar = filter_bar.child(
        forged_interactive(
            "bp-comfort-toggle",
            if draft.comfort_only {
                HoverTone::Active
            } else {
                HoverTone::Standard
            },
            p,
            move |_, w, cx| d_comfort(DraftUiAction::ToggleComfortOnly, w, cx),
        )
        .h(px(21.0))
        .px(px(6.0))
        .rounded(px(2.0))
        .bg(if draft.comfort_only {
            p.gold_plate_bg
        } else {
            p.bg_recessed
        })
        .border_1()
        .border_color(if draft.comfort_only {
            p.gold_bright
        } else {
            p.bronze_hairline
        })
        .flex()
        .items_center()
        .gap(px(3.0))
        .text_size(px(9.2))
        .text_color(if draft.comfort_only {
            p.gold_bright
        } else {
            p.text_muted
        })
        .child(svg_icon(
            if draft.comfort_only {
                icons::STAR_FILLED
            } else {
                icons::STAR_OUTLINE
            },
            9.0,
            if draft.comfort_only {
                p.gold_bright
            } else {
                p.text_muted
            },
        ))
        .child(SharedString::from(tr(lang, UiKey::DraftComfortOnly))),
    );
    scroll_col = scroll_col.child(filter_bar);

    // 6. Missing Role Gaps strip
    if !report.role_gaps.is_empty() {
        scroll_col = scroll_col.child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .children(report.role_gaps.iter().take(4).map(|g| {
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(2.0))
                        .bg(p.dire_bg)
                        .border_1()
                        .border_color(p.dire_red)
                        .text_size(px(9.0))
                        .text_color(p.text_warm)
                        .child(SharedString::from(g.clone()))
                })),
        );
    }

    // 7. Pick / Ban Recommendations tab switch + Top-5 Cards
    let is_pick_tab = props.rec_tab == DraftAction::Pick;
    scroll_col = scroll_col.child(
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                forged_interactive(
                    "bp-tab-pick",
                    if is_pick_tab {
                        HoverTone::Active
                    } else {
                        HoverTone::Standard
                    },
                    p,
                    move |_, w, cx| d_pick_tab(DraftUiAction::SetRecTab(DraftAction::Pick), w, cx),
                )
                .flex_1()
                .h(px(24.0))
                .rounded(px(2.0))
                .bg(if is_pick_tab {
                    p.gold_plate_bg
                } else {
                    p.bg_recessed
                })
                .border_1()
                .border_color(if is_pick_tab {
                    p.gold_plate_border
                } else {
                    p.bronze_hairline
                })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.5))
                .font_family(FONT_SERIF)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if is_pick_tab { p.text_ivory } else { p.text_muted })
                .child(SharedString::from(tr(lang, UiKey::PickRecs))),
            )
            .child(
                forged_interactive(
                    "bp-tab-ban",
                    if !is_pick_tab {
                        HoverTone::Active
                    } else {
                        HoverTone::Standard
                    },
                    p,
                    move |_, w, cx| d_ban_tab(DraftUiAction::SetRecTab(DraftAction::Ban), w, cx),
                )
                .flex_1()
                .h(px(24.0))
                .rounded(px(2.0))
                .bg(if !is_pick_tab {
                    p.dire_bg
                } else {
                    p.bg_recessed
                })
                .border_1()
                .border_color(if !is_pick_tab {
                    p.dire_red
                } else {
                    p.bronze_hairline
                })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.5))
                .font_family(FONT_SERIF)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if !is_pick_tab {
                    p.text_ivory
                } else {
                    p.text_muted
                })
                .child(SharedString::from(tr(lang, UiKey::BanRecs))),
            ),
    );

    let active_list: &[Recommendation] = if is_pick_tab {
        if report.action_mode == DraftAction::Pick {
            &report.recommendations
        } else {
            &report.recommendations
        }
    } else {
        &report.ban_recommendations
    };

    for (idx, rec) in active_list.iter().take(5).enumerate() {
        scroll_col = scroll_col.child(render_rec_card(
            idx,
            rec,
            props.rec_tab,
            props,
            p,
            dispatch.clone(),
        ));
    }

    let mut root = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .child(meta_bar)
        .child(scroll_col);

    // 8. Inline IME Hero Search Modal
    if props.search_active {
        let d_bg = dispatch.clone();
        let d_x = dispatch.clone();

        let mut hit_list = div().w_full().flex().flex_col().gap(px(4.0));
        if props.search_hits.is_empty() {
            hit_list = hit_list.child(
                div()
                    .w_full()
                    .p(px(12.0))
                    .text_size(px(10.5))
                    .text_color(p.text_dim)
                    .child(SharedString::from(tr(lang, UiKey::DraftNoMatches))),
            );
        } else {
            for (idx, hit) in props.search_hits.iter().enumerate() {
                let selected = idx == props.selected_hit_idx;
                let hid = hit.hero_id;
                let d_sel = dispatch.clone();
                let h_name = props
                    .db
                    .hero(hid)
                    .map(|h| h.localized_name(lang))
                    .unwrap_or_else(|| hit.en.clone());
                hit_list = hit_list.child(
                    forged_interactive(
                        SharedString::from(format!("bp-search-hit-{idx}")),
                        if selected {
                            HoverTone::Active
                        } else {
                            HoverTone::CardRow
                        },
                        p,
                        move |_, w, cx| d_sel(DraftUiAction::SelectSearchHit(hid), w, cx),
                    )
                    .w_full()
                    .p(px(6.0))
                    .rounded(px(2.0))
                    .bg(if selected { p.gold_plate_bg } else { p.bg_card })
                    .border_1()
                    .border_color(if selected {
                        p.gold_bright
                    } else {
                        p.bronze_hairline
                    })
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when_some(props.assets.hero_portrait(hid), |el, im| {
                        el.child(img(im).w(px(42.0)).h(px(24.0)).rounded(px(1.5)))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_ivory)
                            .truncate()
                            .child(SharedString::from(h_name)),
                    ),
                );
            }
        }

        root = root.child(
            div()
                .id("bp-search-backdrop")
                .absolute()
                .inset_0()
                .bg(rgba(0x06040AB8))
                .p(px(14.0))
                .flex()
                .items_start()
                .justify_center()
                .pt(px(28.0))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    d_bg(DraftUiAction::CloseSearch, w, cx);
                })
                .child(
                    div()
                        .w_full()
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
                                        .flex_1()
                                        .child(section_eyebrow(tr(lang, UiKey::DraftSearchHint), p)),
                                )
                                .child(
                                    forged_interactive(
                                        "bp-search-close",
                                        HoverTone::Danger,
                                        p,
                                        move |_, w, cx| d_x(DraftUiAction::CloseSearch, w, cx),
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
                                            Input::new(props.draft_search_input)
                                                .appearance(false)
                                                .cleanable(true),
                                        ),
                                ),
                        )
                        .child(hit_list),
                ),
        );
    }

    root.into_any_element()
}
