//! Shared GPUI chrome for Dota 2 Build Tracker (DBT) Window 2 (Forged Bronze Theater & Obsidian Iron).
//!
//! Renders the 38px top bar, dual-form collapsed strip, Settings popover (248x356),
//! four-quadrant About modal (344x316), and subtle 22px status footer.
//! All user-visible strings route through `crate::core::i18n::tr`; zero bare CJK, zero Emoji.

use std::sync::Arc;

use gpui::{
    canvas, div, img, prelude::FluentBuilder, px, rgba, AnyElement, App, Div, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, Styled, Window,
};

use crate::core::i18n::{tr, Language, LanguagePref, UiKey};
use crate::core::midway::models_sync::ModelSyncStatus;
use crate::core::model::{AppMode, OpacityPreset};
use crate::core::ui_nav::{CtButtonVisualSpec, CtVisualState, HoverTone, NavRect};
use crate::core::updater::UpdateState;
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_theme::{
    bronze_medallion, forged_interactive, icons, rgba8_to_hsla, section_eyebrow, svg_icon,
    ForgedPalette, FONT_SANS, FONT_SERIF,
};

pub const EXPANDED_W: f32 = 460.0;
pub const EXPANDED_H: f32 = 600.0;
pub const TOP_BAR_H: f32 = 38.0;
pub const SHELL_INSET: f32 = 5.0; // forged_armor_shell: border_2 (2) + p(2) (2) + inner border_1 (1)
pub const COLLAPSED_W: f32 = 184.0;
pub const COLLAPSED_H: f32 = 36.0;
pub const MIDWAY_COLLAPSED_W: f32 = 280.0;
pub const MIDWAY_COLLAPSED_H: f32 = 84.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChromeAction {
    SetMode(AppMode),
    ToggleClickThrough,
    TogglePinTop,
    ToggleSettings,
    ToggleCollapse,
    CloseApp,
    StartDrag,
    SetOpacity(OpacityPreset),
    SetLanguage(LanguagePref),
    ToggleCombatAutoCollapse,
    ResetPanel,
    RefreshMeta,
    TriggerUpdate,
    OpenAbout,
    CloseAbout,
    CloseSettings,
    OpenGithub,
}

/// First-frame fallback DIP rectangle of the `[ClickThrough]` button inside Window 2's REAL
/// client area (`actual_client_w_dip = client_px_w / scale`, zero hardcoded window widths).
/// Steady-state frames read GPUI's prepaint `Bounds<Pixels>` directly from `"top-btn-ct"` /
/// `"strip-btn-ct"` for 0px drift across all DPI scales and `WS_THICKFRAME` border widths.
pub fn ct_floating_rect_dip(actual_client_w_dip: f32, collapsed: bool) -> NavRect {
    if collapsed {
        // Right side has strictly 2 buttons (zero Close button): [CT 38px] gap 4 [Expand 22px] + pad 6 + 5px shell inset
        let btn_w = 38.0;
        let btn_h = 20.0;
        let right_offset = SHELL_INSET + 6.0 + 22.0 + 4.0;
        let x = (actual_client_w_dip - right_offset - btn_w).max(SHELL_INSET);
        let y = SHELL_INSET + (26.0 - btn_h) * 0.5;
        NavRect::new(x, y, btn_w, btn_h)
    } else {
        // Expanded top bar: 5px shell inset + 8px right padding + 4 medallions (24px + 4px gap)
        // Medallions from right: Close, Collapse, Settings, Pin, ClickThrough
        let right_inset = SHELL_INSET + 8.0 + 4.0 * (24.0 + 4.0);
        let btn_w = 24.0;
        let btn_h = 24.0;
        let x = (actual_client_w_dip - right_inset - btn_w).max(SHELL_INSET);
        let y = SHELL_INSET + ((TOP_BAR_H - 1.0) - btn_h) * 0.5;
        NavRect::new(x, y, btn_w, btn_h)
    }
}

pub type CtBoundsCallback = Arc<dyn Fn(bool, NavRect, &mut App) + Send + Sync>;

fn ct_bounds_probe(collapsed: bool, cb: Option<CtBoundsCallback>) -> AnyElement {
    canvas(
        move |bounds, _window, cx| {
            if let Some(ref f) = cb {
                let left: f32 = bounds.origin.x.into();
                let top: f32 = bounds.origin.y.into();
                let w: f32 = bounds.size.width.into();
                let h: f32 = bounds.size.height.into();
                if w >= 1.0 && h >= 1.0 {
                    f(collapsed, NavRect::new(left, top, w, h), cx);
                }
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

pub struct TopBarProps<'a> {
    pub lang: Language,
    pub mode: AppMode,
    pub opacity: OpacityPreset,
    pub click_through: bool,
    pub ct_hovered: bool,
    pub ct_pressed: bool,
    pub on_ct_bounds: Option<CtBoundsCallback>,
    pub pinned_topmost: bool,
    pub settings_open: bool,
    pub model_sync_status: ModelSyncStatus,
    pub update_state: &'a UpdateState,
    pub assets: &'a Arc<GpuiAssetCache>,
}

pub fn render_top_bar<F>(props: &TopBarProps<'_>, p: &ForgedPalette, dispatch: F) -> Div
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let is_bp = props.mode == AppMode::DraftBp;
    let is_mw = props.mode == AppMode::Midway;
    let has_update = matches!(props.update_state, UpdateState::Available(_));
    let syncing_models = matches!(props.model_sync_status, ModelSyncStatus::Syncing);

    let d_drag = dispatch.clone();
    let d_bp = dispatch.clone();
    let d_mw = dispatch.clone();
    let d_upd = dispatch.clone();
    let d_ct = dispatch.clone();
    let d_pin = dispatch.clone();
    let d_cfg = dispatch.clone();
    let d_col = dispatch.clone();
    let d_close = dispatch.clone();

    type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
    let mode_tab = |id: &'static str,
                    label: &'static str,
                    active: bool,
                    on_click: ClickHandler| {
        let tone = if active {
            HoverTone::Active
        } else {
            HoverTone::Standard
        };
        let (bg, border, fg) = if active {
            (p.gold_plate_bg, p.gold_plate_border, p.text_ivory)
        } else {
            (p.bg_recessed, p.bronze_hairline, p.text_muted)
        };
        forged_interactive(id, tone, p, move |ev, w, cx| on_click(ev, w, cx))
            .h(px(24.0))
            .px(px(9.0))
            .rounded(px(2.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.5))
            .font_family(FONT_SERIF)
            .font_weight(if active {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg)
            .child(SharedString::from(label))
    };

    let mut bar = div()
        .w_full()
        .h(px(TOP_BAR_H))
        .bg(p.bg_topbar)
        .border_b_1()
        .border_color(p.bronze_inner)
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        // Left: brand icon + segmented mode switcher + flexible drag region
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex()
                .items_center()
                .gap(px(6.0))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    d_drag(ChromeAction::StartDrag, w, cx);
                })
                .child(
                    img(props.assets.brand_icon.clone())
                        .w(px(18.0))
                        .h(px(18.0))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .child(mode_tab(
                            "top-mode-bp",
                            tr(lang, UiKey::ModeBp),
                            is_bp,
                            Box::new(move |_, w, cx| d_bp(ChromeAction::SetMode(AppMode::DraftBp), w, cx)),
                        ))
                        .child(mode_tab(
                            "top-mode-mw",
                            tr(lang, UiKey::ModeMidway),
                            is_mw,
                            Box::new(move |_, w, cx| d_mw(ChromeAction::SetMode(AppMode::Midway), w, cx)),
                        )),
                )
                .when(syncing_models, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(2.0))
                            .bg(p.bg_recessed)
                            .border_1()
                            .border_color(p.bronze_hairline)
                            .text_size(px(9.5))
                            .text_color(p.gold_bright)
                            .truncate()
                            .child(SharedString::from(tr(lang, UiKey::SyncingModels))),
                    )
                })
                .when(!syncing_models && has_update, |el| {
                    let d_upd = d_upd.clone();
                    el.child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                forged_interactive(
                                    "top-update-pill",
                                    HoverTone::Active,
                                    p,
                                    move |_, w, cx| d_upd(ChromeAction::TriggerUpdate, w, cx),
                                )
                                .h(px(20.0))
                                .px(px(6.0))
                                .rounded(px(2.0))
                                .bg(p.gold_plate_bg)
                                .border_1()
                                .border_color(p.gold_plate_border)
                                .flex()
                                .items_center()
                                .text_size(px(9.5))
                                .font_family(FONT_SANS)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.gold_bright)
                                .truncate()
                                .child(SharedString::from(tr(lang, UiKey::UpdateNow))),
                            ),
                    )
                }),
        );

    // Right: 5 circular Forged Bronze medallions
    let mut cfg_btn = bronze_medallion(
        "top-btn-settings",
        icons::SETTINGS,
        props.settings_open,
        false,
        p,
        move |_, w, cx| d_cfg(ChromeAction::ToggleSettings, w, cx),
    );
    if has_update {
        cfg_btn = cfg_btn.relative().child(
            div()
                .absolute()
                .top(px(1.0))
                .right(px(1.0))
                .w(px(6.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(p.gold_bright),
        );
    }

    let ct_state = if !props.click_through {
        CtVisualState::Off
    } else if props.ct_pressed {
        CtVisualState::OnPressed
    } else if props.ct_hovered {
        CtVisualState::OnHover
    } else {
        CtVisualState::On
    };
    let ct_spec = CtButtonVisualSpec::resolve(props.mode, false, ct_state, props.opacity);
    let ct_btn = forged_interactive(
        "top-btn-ct",
        if props.click_through {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        p,
        move |_, w, cx| d_ct(ChromeAction::ToggleClickThrough, w, cx),
    )
    .relative()
    .w(px(24.0))
    .h(px(24.0))
    .rounded(px(12.0))
    .bg(rgba8_to_hsla(ct_spec.bg))
    .border_1()
    .border_color(rgba8_to_hsla(ct_spec.border))
    .flex()
    .items_center()
    .justify_center()
    .child(
        div()
            .pt(px(ct_spec.press_offset_y_dip))
            .flex()
            .items_center()
            .justify_center()
            .child(svg_icon(icons::CLICK_THROUGH, 12.0, rgba8_to_hsla(ct_spec.fg))),
    )
    .child(ct_bounds_probe(false, props.on_ct_bounds.clone()));

    bar = bar.child(
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .flex_shrink_0()
            .child(ct_btn)
            .child(bronze_medallion(
                "top-btn-pin",
                icons::PIN,
                props.pinned_topmost,
                false,
                p,
                move |_, w, cx| d_pin(ChromeAction::TogglePinTop, w, cx),
            ))
            .child(cfg_btn)
            .child(bronze_medallion(
                "top-btn-collapse",
                icons::COLLAPSE,
                false,
                false,
                p,
                move |_, w, cx| d_col(ChromeAction::ToggleCollapse, w, cx),
            ))
            .child(bronze_medallion(
                "top-btn-close",
                icons::CLOSE,
                false,
                true,
                p,
                move |_, w, cx| d_close(ChromeAction::CloseApp, w, cx),
            )),
    );

    bar
}

/// Dual-form collapsed strip (standard 184x36 or Midway 280x84 with wrapped combat guide).
/// Strictly hosts ONLY `[ClickThrough]` and `[Expand]` (zero Close button).
#[allow(clippy::too_many_arguments)]
pub fn render_collapsed_strip<F>(
    lang: Language,
    mode: AppMode,
    opacity: OpacityPreset,
    click_through: bool,
    ct_hovered: bool,
    ct_pressed: bool,
    on_ct_bounds: Option<CtBoundsCallback>,
    midway_title: Option<String>,
    midway_guide: Option<String>,
    assets: &Arc<GpuiAssetCache>,
    p: &ForgedPalette,
    dispatch: F,
) -> Div
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let d_drag = dispatch.clone();
    let d_ct = dispatch.clone();
    let d_exp = dispatch.clone();

    let ct_state = if !click_through {
        CtVisualState::Off
    } else if ct_pressed {
        CtVisualState::OnPressed
    } else if ct_hovered {
        CtVisualState::OnHover
    } else {
        CtVisualState::On
    };
    let ct_spec = CtButtonVisualSpec::resolve(mode, true, ct_state, opacity);
    let ct_bg = rgba8_to_hsla(ct_spec.bg);
    let ct_border = rgba8_to_hsla(ct_spec.border);
    let ct_fg = rgba8_to_hsla(ct_spec.fg);

    let top_row = div()
        .w_full()
        .h(px(26.0))
        .px(px(6.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex()
                .items_center()
                .gap(px(5.0))
                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                    d_drag(ChromeAction::StartDrag, w, cx);
                })
                .child(
                    img(assets.brand_icon.clone())
                        .w(px(15.0))
                        .h(px(15.0))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_family(FONT_SERIF)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text_ivory)
                        .truncate()
                        .child(SharedString::from(
                            midway_title.unwrap_or_else(|| "DBT".to_string()),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                .child(
                    forged_interactive(
                        "strip-btn-ct",
                        if click_through {
                            HoverTone::Active
                        } else {
                            HoverTone::Standard
                        },
                        p,
                        move |_, w, cx| d_ct(ChromeAction::ToggleClickThrough, w, cx),
                    )
                    .relative()
                    .w(px(38.0))
                    .h(px(20.0))
                    .rounded(px(2.0))
                    .bg(ct_bg)
                    .border_1()
                    .border_color(ct_border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .pt(px(ct_spec.press_offset_y_dip))
                    .text_size(px(9.0))
                    .font_family(FONT_SANS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ct_fg)
                    .child(SharedString::from(tr(lang, UiKey::ClickThrough)))
                    .child(ct_bounds_probe(true, on_ct_bounds)),
                )
                .child(
                    forged_interactive("strip-btn-expand", HoverTone::Standard, p, move |_, w, cx| {
                        d_exp(ChromeAction::ToggleCollapse, w, cx);
                    })
                    .w(px(22.0))
                    .h(px(20.0))
                    .rounded(px(2.0))
                    .bg(p.bg_recessed)
                    .border_1()
                    .border_color(p.bronze_hairline)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg_icon(icons::EXPAND, 11.0, p.text_warm)),
                ),
        );

    let mut strip = div()
        .size_full()
        .bg(p.bg_topbar)
        .flex()
        .flex_col()
        .justify_start()
        .child(top_row);

    if let Some(guide) = midway_guide {
        if !guide.trim().is_empty() {
            strip = strip.child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h(px(0.0))
                    .px(px(8.0))
                    .pt(px(2.0))
                    .pb(px(5.0))
                    .border_t_1()
                    .border_color(p.bronze_hairline)
                    .bg(p.bg_recessed)
                    .text_size(px(10.5))
                    .line_height(px(14.5))
                    .font_family(FONT_SANS)
                    .text_color(p.text_warm)
                    .overflow_hidden()
                    .child(SharedString::from(guide)),
            );
        }
    }

    strip
}

/// Anchored 248x356 Settings popover drawer (rendered over translucent backdrop).
pub fn render_settings_popover<F>(
    lang: Language,
    lang_pref: LanguagePref,
    opacity: OpacityPreset,
    combat_auto_collapse: bool,
    update_state: &UpdateState,
    p: &ForgedPalette,
    dispatch: F,
) -> AnyElement
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let d_close = dispatch.clone();
    let d_combat = dispatch.clone();
    let d_reset = dispatch.clone();
    let d_refresh = dispatch.clone();
    let d_upd = dispatch.clone();
    let d_about = dispatch.clone();
    let d_auto_lang = dispatch.clone();

    let opacity_buttons = OpacityPreset::ALL.into_iter().map(|preset| {
        let active = preset == opacity;
        let d = dispatch.clone();
        let label = preset.label(lang);
        let (bg, border, fg) = if active {
            (p.gold_plate_bg, p.gold_plate_border, p.text_ivory)
        } else {
            (p.bg_recessed, p.bronze_hairline, p.text_muted)
        };
        forged_interactive(
            SharedString::from(format!("cfg-op-{preset:?}")),
            if active {
                HoverTone::Active
            } else {
                HoverTone::Standard
            },
            p,
            move |_, w, cx| d(ChromeAction::SetOpacity(preset), w, cx),
        )
        .flex_1()
        .h(px(22.0))
        .rounded(px(2.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.0))
        .text_color(fg)
        .child(SharedString::from(label))
    });

    let is_auto = lang_pref.is_auto();
    let mut lang_rows = div().flex().flex_col().gap(px(3.0));
    for chunk in Language::DISPLAY_ORDER.chunks(2) {
        let mut row = div().flex().items_center().gap(px(4.0));
        for &opt in chunk {
            let active = lang_pref == LanguagePref::Fixed(opt);
            let d = dispatch.clone();
            let (bg, border, fg) = if active {
                (p.gold_plate_bg, p.gold_plate_border, p.text_ivory)
            } else {
                (p.bg_recessed, p.bronze_hairline, p.text_warm)
            };
            row = row.child(
                forged_interactive(
                    SharedString::from(format!("cfg-lang-{}", opt.code())),
                    if active {
                        HoverTone::Active
                    } else {
                        HoverTone::Standard
                    },
                    p,
                    move |_, w, cx| d(ChromeAction::SetLanguage(LanguagePref::Fixed(opt)), w, cx),
                )
                .flex_1()
                .h(px(21.0))
                .px(px(5.0))
                .rounded(px(2.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(fg)
                .truncate()
                .child(SharedString::from(opt.native_label())),
            );
        }
        lang_rows = lang_rows.child(row);
    }

    let update_label: String = match update_state {
        UpdateState::Checking => tr(lang, UiKey::CheckingUpdates).to_string(),
        UpdateState::Downloading { .. } => {
            let pct = update_state.progress_percent().unwrap_or(0);
            format!("{} {}%", tr(lang, UiKey::DownloadingUpdate), pct)
        }
        UpdateState::Installing => tr(lang, UiKey::InstallingUpdate).to_string(),
        UpdateState::Available(m) => format!("{} v{}", tr(lang, UiKey::UpdateNow), m.version),
        _ => tr(lang, UiKey::CheckUpdates).to_string(),
    };
    let update_highlight = matches!(update_state, UpdateState::Available(_));

    type ActionClick = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
    let action_row = |id: &'static str,
                      label: String,
                      highlight: bool,
                      on_click: ActionClick| {
        let (bg, border, fg) = if highlight {
            (p.gold_plate_bg, p.gold_plate_border, p.gold_bright)
        } else {
            (p.bg_card, p.bronze_hairline, p.text_warm)
        };
        forged_interactive(
            id,
            if highlight {
                HoverTone::Active
            } else {
                HoverTone::CardRow
            },
            p,
            move |ev, w, cx| on_click(ev, w, cx),
        )
        .w_full()
        .h(px(25.0))
        .px(px(8.0))
        .rounded(px(2.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.0))
        .text_color(fg)
        .child(SharedString::from(label))
        .child(svg_icon(icons::CHEVRON_RIGHT, 11.0, p.text_muted))
    };

    div()
        .id("settings-backdrop")
        .absolute()
        .top(px(TOP_BAR_H))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .bg(rgba(0x06040A88))
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            d_close(ChromeAction::CloseSettings, w, cx);
        })
        .child(
            div()
                .absolute()
                .top(px(4.0))
                .right(px(8.0))
                .w(px(248.0))
                .bg(p.bg_popover)
                .border_2()
                .border_color(p.bronze_outer)
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .font_family(FONT_SANS)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Opacity section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_ivory)
                                .child(SharedString::from(tr(lang, UiKey::OpacityLabel))),
                        )
                        .child(div().flex().items_center().gap(px(4.0)).children(opacity_buttons)),
                )
                // Language section
                .child(
                    div()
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
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text_ivory)
                                        .child(SharedString::from(tr(lang, UiKey::LanguageLabel))),
                                )
                                .child(
                                    forged_interactive(
                                        "cfg-lang-auto",
                                        if is_auto {
                                            HoverTone::Active
                                        } else {
                                            HoverTone::Standard
                                        },
                                        p,
                                        move |_, w, cx| {
                                            d_auto_lang(
                                                ChromeAction::SetLanguage(LanguagePref::Auto),
                                                w,
                                                cx,
                                            );
                                        },
                                    )
                                    .h(px(19.0))
                                    .px(px(6.0))
                                    .rounded(px(2.0))
                                    .bg(if is_auto {
                                        p.gold_plate_bg
                                    } else {
                                        p.bg_recessed
                                    })
                                    .border_1()
                                    .border_color(if is_auto {
                                        p.gold_plate_border
                                    } else {
                                        p.bronze_hairline
                                    })
                                    .flex()
                                    .items_center()
                                    .text_size(px(9.5))
                                    .text_color(if is_auto {
                                        p.text_ivory
                                    } else {
                                        p.text_muted
                                    })
                                    .child(SharedString::from(tr(lang, UiKey::LanguageFollowSystem))),
                                ),
                        )
                        .child(lang_rows),
                )
                // Combat auto-collapse switch
                .child(
                    forged_interactive(
                        "cfg-combat-toggle",
                        HoverTone::CardRow,
                        p,
                        move |_, w, cx| d_combat(ChromeAction::ToggleCombatAutoCollapse, w, cx),
                    )
                    .w_full()
                    .h(px(26.0))
                    .px(px(8.0))
                    .rounded(px(2.0))
                    .bg(p.bg_card)
                    .border_1()
                    .border_color(p.bronze_hairline)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(p.text_warm)
                            .child(SharedString::from(tr(lang, UiKey::CombatAutoCollapse))),
                    )
                    .child(
                        div()
                            .w(px(28.0))
                            .h(px(14.0))
                            .rounded(px(7.0))
                            .bg(if combat_auto_collapse {
                                p.gold_plate_bg
                            } else {
                                p.bg_recessed
                            })
                            .border_1()
                            .border_color(if combat_auto_collapse {
                                p.gold_bright
                            } else {
                                p.bronze_hairline
                            })
                            .px(px(2.0))
                            .flex()
                            .items_center()
                            .when(combat_auto_collapse, |el| el.justify_end())
                            .child(
                                div()
                                    .w(px(10.0))
                                    .h(px(10.0))
                                    .rounded(px(5.0))
                                    .bg(if combat_auto_collapse {
                                        p.gold_bright
                                    } else {
                                        p.text_dim
                                    }),
                            ),
                    ),
                )
                // Divider + action rows
                .child(div().w_full().h(px(1.0)).bg(p.bronze_hairline))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(action_row(
                            "cfg-reset",
                            tr(lang, UiKey::ResetPanel).to_string(),
                            false,
                            Box::new(move |_, w, cx| d_reset(ChromeAction::ResetPanel, w, cx)),
                        ))
                        .child(action_row(
                            "cfg-refresh-meta",
                            tr(lang, UiKey::RefreshMeta).to_string(),
                            false,
                            Box::new(move |_, w, cx| d_refresh(ChromeAction::RefreshMeta, w, cx)),
                        ))
                        .child(action_row(
                            "cfg-update",
                            update_label,
                            update_highlight,
                            Box::new(move |_, w, cx| d_upd(ChromeAction::TriggerUpdate, w, cx)),
                        ))
                        .child(action_row(
                            "cfg-about",
                            tr(lang, UiKey::AboutApp).to_string(),
                            false,
                            Box::new(move |_, w, cx| d_about(ChromeAction::OpenAbout, w, cx)),
                        )),
                ),
        )
        .into_any_element()
}

/// Four-quadrant Forged Bronze About modal (344x316 DIP centered).
pub fn render_about_modal<F>(
    lang: Language,
    update_state: &UpdateState,
    assets: &Arc<GpuiAssetCache>,
    p: &ForgedPalette,
    dispatch: F,
) -> AnyElement
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let d_bg = dispatch.clone();
    let d_x = dispatch.clone();
    let d_close = dispatch.clone();
    let d_gh = dispatch.clone();
    let d_upd = dispatch.clone();

    let version_str = format!("v{}", env!("CARGO_PKG_VERSION"));
    let notes_text: String = match update_state {
        UpdateState::Available(m) if !m.notes.trim().is_empty() => m.notes.clone(),
        UpdateState::UpToDate => tr(lang, UiKey::AboutUpToDate).to_string(),
        UpdateState::Failed(msg) => msg.clone(),
        _ => tr(lang, UiKey::AboutNoNotes).to_string(),
    };
    let upd_btn_text: String = match update_state {
        UpdateState::Available(m) => format!("{} v{}", tr(lang, UiKey::UpdateNow), m.version),
        UpdateState::Checking => tr(lang, UiKey::CheckingUpdates).to_string(),
        UpdateState::Downloading { .. } => format!(
            "{} {}%",
            tr(lang, UiKey::DownloadingUpdate),
            update_state.progress_percent().unwrap_or(0)
        ),
        UpdateState::Installing => tr(lang, UiKey::InstallingUpdate).to_string(),
        _ => tr(lang, UiKey::CheckUpdates).to_string(),
    };
    let has_upd = matches!(update_state, UpdateState::Available(_));

    div()
        .id("about-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x06040AB8))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            d_bg(ChromeAction::CloseAbout, w, cx);
        })
        .child(
            div()
                .w(px(344.0))
                .bg(p.bg_popover)
                .border_2()
                .border_color(p.bronze_outer)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .font_family(FONT_SANS)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                // Quadrant 1: Brand header
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    img(assets.brand_icon.clone())
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(15.0))
                                                .font_family(FONT_SERIF)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.text_ivory)
                                                .child("Dota 2 Build Tracker"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(p.text_muted)
                                                .child(SharedString::from(tr(
                                                    lang,
                                                    UiKey::AboutSubtitle,
                                                ))),
                                        ),
                                ),
                        )
                        .child(bronze_medallion(
                            "about-btn-x",
                            icons::CLOSE,
                            false,
                            true,
                            p,
                            move |_, w, cx| d_x(ChromeAction::CloseAbout, w, cx),
                        )),
                )
                // Quadrant 2: Version / Author / License strip
                .child(
                    div()
                        .w_full()
                        .p(px(8.0))
                        .bg(p.bg_recessed)
                        .border_1()
                        .border_color(p.bronze_hairline)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(p.text_dim)
                                        .child(SharedString::from(tr(lang, UiKey::AboutVersion))),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.gold_bright)
                                        .child(SharedString::from(version_str)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(p.text_dim)
                                        .child(SharedString::from(tr(
                                            lang,
                                            UiKey::AboutAuthorLabel,
                                        ))),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_warm)
                                        .child("RinChan"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(p.text_dim)
                                        .child(SharedString::from(tr(lang, UiKey::AboutLicense))),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_warm)
                                        .child("MIT"),
                                ),
                        ),
                )
                // Quadrant 3: Release Notes & Credits
                .child(section_eyebrow(tr(lang, UiKey::AboutReleaseNotes), p))
                .child(
                    div()
                        .w_full()
                        .min_h(px(62.0))
                        .max_h(px(96.0))
                        .p(px(8.0))
                        .bg(p.bg_card)
                        .border_1()
                        .border_color(p.bronze_hairline)
                        .text_size(px(10.5))
                        .text_color(p.text_warm)
                        .overflow_hidden()
                        .child(SharedString::from(notes_text)),
                )
                .child(
                    div()
                        .text_size(px(9.5))
                        .text_color(p.text_dim)
                        .child(SharedString::from(tr(lang, UiKey::AboutCredits))),
                )
                // Quadrant 4: Footer actions
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            forged_interactive(
                                "about-btn-github",
                                HoverTone::Standard,
                                p,
                                move |_, w, cx| d_gh(ChromeAction::OpenGithub, w, cx),
                            )
                            .h(px(26.0))
                            .px(px(8.0))
                            .rounded(px(2.0))
                            .bg(p.bg_card)
                            .border_1()
                            .border_color(p.bronze_hairline)
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .text_size(px(10.5))
                            .text_color(p.text_warm)
                            .child(svg_icon(icons::EXTERNAL_LINK, 11.0, p.gold_plate_border))
                            .child(SharedString::from(tr(lang, UiKey::AboutOpenGithub))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    forged_interactive(
                                        "about-btn-update",
                                        if has_upd {
                                            HoverTone::Active
                                        } else {
                                            HoverTone::Standard
                                        },
                                        p,
                                        move |_, w, cx| d_upd(ChromeAction::TriggerUpdate, w, cx),
                                    )
                                    .h(px(26.0))
                                    .px(px(8.0))
                                    .rounded(px(2.0))
                                    .bg(if has_upd {
                                        p.gold_plate_bg
                                    } else {
                                        p.bg_card
                                    })
                                    .border_1()
                                    .border_color(if has_upd {
                                        p.gold_plate_border
                                    } else {
                                        p.bronze_hairline
                                    })
                                    .flex()
                                    .items_center()
                                    .text_size(px(10.5))
                                    .text_color(if has_upd {
                                        p.gold_bright
                                    } else {
                                        p.text_warm
                                    })
                                    .child(SharedString::from(upd_btn_text)),
                                )
                                .child(
                                    forged_interactive(
                                        "about-btn-close",
                                        HoverTone::Standard,
                                        p,
                                        move |_, w, cx| d_close(ChromeAction::CloseAbout, w, cx),
                                    )
                                    .h(px(26.0))
                                    .px(px(10.0))
                                    .rounded(px(2.0))
                                    .bg(p.bg_recessed)
                                    .border_1()
                                    .border_color(p.bronze_hairline)
                                    .flex()
                                    .items_center()
                                    .text_size(px(10.5))
                                    .text_color(p.text_warm)
                                    .child(SharedString::from(tr(lang, UiKey::AboutClose))),
                                ),
                        ),
                ),
        )
        .into_any_element()
}

/// Subtle 22px recessed bronze status footer strip.
pub fn render_footer_status(
    lang: Language,
    click_through: bool,
    status_left: &str,
    toast: Option<&str>,
    p: &ForgedPalette,
) -> Div {
    let right_text = if click_through {
        tr(lang, UiKey::ClickThroughExitTip).to_string()
    } else if let Some(t) = toast {
        t.to_string()
    } else {
        format!("v{}", env!("CARGO_PKG_VERSION"))
    };

    div()
        .w_full()
        .h(px(22.0))
        .bg(p.bg_recessed)
        .border_t_1()
        .border_color(p.bronze_hairline)
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .font_family(FONT_SANS)
        .child(
            div()
                .text_size(px(9.5))
                .text_color(p.text_muted)
                .truncate()
                .child(SharedString::from(status_left.to_string())),
        )
        .child(
            div()
                .text_size(px(9.5))
                .text_color(if click_through {
                    p.gold_bright
                } else {
                    p.text_dim
                })
                .truncate()
                .child(SharedString::from(right_text)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ct_floating_rect_matches_shell_inset_and_never_overlaps_expand() {
        // Expanded real client width 444 DIP (460 outer minus 2x8 WS_THICKFRAME invisible borders):
        // CT medallion is 24x24 to the left of [Pin][Settings][Collapse][Close]
        let exp_444 = ct_floating_rect_dip(444.0, false);
        assert_eq!(exp_444.left, 295.0);
        assert_eq!(exp_444.right, 319.0);
        assert_eq!(exp_444.top, 11.5);
        assert_eq!(exp_444.bottom, 35.5);

        // Full 460 DIP client width (borderless): right-aligned identically to client width
        let exp_460 = ct_floating_rect_dip(460.0, false);
        assert_eq!(exp_460.left, 311.0);
        assert_eq!(exp_460.right, 335.0);

        // Standard collapsed (168 DIP real client width when 184 outer - 16 NC border):
        // right side has ONLY [CT 38x20] gap 4 [Expand 22x20]
        let col_std = ct_floating_rect_dip(168.0, true);
        let expand_left_std = 168.0 - SHELL_INSET - 6.0 - 22.0;
        assert_eq!(col_std.left, 93.0);
        assert_eq!(col_std.right, 131.0);
        assert_eq!(col_std.top, 8.0);
        assert_eq!(col_std.bottom, 28.0);
        assert!(
            col_std.right + 4.0 <= expand_left_std,
            "Window 3 CT button must never overlap Collapsed Expand button"
        );

        // Midway collapsed (264 DIP real client width when 280 outer - 16 NC border):
        let col_mw = ct_floating_rect_dip(264.0, true);
        let expand_left_mw = 264.0 - SHELL_INSET - 6.0 - 22.0;
        assert_eq!(col_mw.left, 189.0);
        assert_eq!(col_mw.right, 227.0);
        assert_eq!(col_mw.top, 8.0);
        assert_eq!(col_mw.bottom, 28.0);
        assert!(col_mw.right + 4.0 <= expand_left_mw);
    }
}
