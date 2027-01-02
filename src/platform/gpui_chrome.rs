//! Shared Panorama Dark-Timber & Tarnished-Brass GPUI chrome for DBT Window 2.
//!
//! Implements `DIVERGE_DESIGN.md` §2.3, §3.1, §4.1, and §4.2:
//! - 38 DIP shared top bar (brand icon, sunken dual-mode track with CrimsonVelvetGold active
//!   plaque, unbroken drag region, 5 square 24×24 bevel keys, Window 3 `ct_bounds_probe`).
//! - Dual-form collapsed strip (`184×36` standard & `280×84` Midway combat guide) strictly
//!   enforcing click-through locking of `[Expand]` (ZERO Close button).
//! - High-occlusion (`>= 0.96`) 248 DIP Settings popover with 3-segment opacity rail,
//!   10-language native-order 2×5 bevel grid, sunken mechanical toggle switch, and 4 action rows.
//! - High-occlusion (`>= 0.96`) 344 DIP riveted About & Self-Update modal with 8 DIP forged-gold
//!   download progress rail.
//! - 22 DIP sunken status footer with emerald pulse dot and tabular version / click-through tip.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    canvas, div, ease_out_quint, img, linear_color_stop, linear_gradient, prelude::FluentBuilder,
    px, rgba, Animation, AnimationExt, AnyElement, App, Div, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ObjectFit, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Window,
};

use crate::core::i18n::{tr, Language, LanguagePref, UiKey};
use crate::core::midway::models_sync::ModelSyncStatus;
use crate::core::model::{AppMode, OpacityPreset};
use crate::core::ui_nav::{ct_floating_rect_dip_for_molding, NavRect};
use crate::core::updater::UpdateState;
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_bevel::{
    chevron_icon, diamond_emblem, outer_shell_molding_overlay, panorama_bevel_control,
    top_corner_rivets_overlay, topbar_icon, BevelSpec, BevelTone, ChevronDir, ExternalControlState,
    TopbarIcon,
};
use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, tnum_features, PanoramaTheme, COLLAPSED_H_DIP, COLLAPSED_TOP_ROW_H_DIP,
    COLLAPSED_W_DIP, FONT_DISPLAY, FONT_NUM, FONT_UI, MIDWAY_COLLAPSED_H_DIP,
    MIDWAY_COLLAPSED_W_DIP, OUTER_MOLDING_DIP, STATUS_BAR_H_DIP, TOP_BAR_H_DIP, WINDOW_H_DIP,
    WINDOW_W_DIP,
};

pub const EXPANDED_W: f32 = WINDOW_W_DIP;
pub const EXPANDED_H: f32 = WINDOW_H_DIP;
pub const TOP_BAR_H: f32 = TOP_BAR_H_DIP;
pub const COLLAPSED_W: f32 = COLLAPSED_W_DIP;
pub const COLLAPSED_H: f32 = COLLAPSED_H_DIP;
pub const MIDWAY_COLLAPSED_W: f32 = MIDWAY_COLLAPSED_W_DIP;
pub const MIDWAY_COLLAPSED_H: f32 = MIDWAY_COLLAPSED_H_DIP;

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
    DownloadModels,
    OpenAbout,
    CloseAbout,
    CloseSettings,
    OpenGithub,
    OpenUrl(&'static str),
}

pub const UPSTREAM_MOM_PLUS_URL: &str = "https://github.com/umidsodikov/midway-of-madness-plus";
pub const UPSTREAM_DC_BUILD_BRAIN_URL: &str = "https://github.com/madonchik123/dc-build-brain";
pub const UPSTREAM_MOM_WIKI_URL: &str = "https://midwayofmadness.wiki.gg/";
pub const UPSTREAM_OPENDOTA_URL: &str = "https://www.opendota.com/";
pub const DBT_ISSUES_URL: &str = "https://github.com/rinchan-hoshino/dota2-build-tracker/issues";

/// First-frame fallback DIP rectangle of the `[ClickThrough]` button inside Window 2's REAL
/// client area (`actual_client_w_dip = client_px_w / scale`, zero hardcoded window widths).
/// Steady-state frames read GPUI's prepaint `Bounds<Pixels>` directly from `"top-btn-ct"` /
/// `"strip-btn-ct"` for 0px drift across all DPI scales and `WS_THICKFRAME` border widths.
pub fn ct_floating_rect_dip(actual_client_w_dip: f32, collapsed: bool) -> NavRect {
    ct_floating_rect_dip_for_molding(actual_client_w_dip, collapsed)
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

/// Shared 38 DIP Panorama top bar (identical across Mode 1 Ranked Draft BP & Mode 2 Midway).
pub fn render_top_bar<F>(props: &TopBarProps<'_>, theme: &PanoramaTheme, dispatch: F) -> Div
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let is_bp = props.mode == AppMode::DraftBp;
    let is_mw = props.mode == AppMode::Midway;
    let has_update_ready = matches!(props.update_state, UpdateState::Available(_));
    let syncing_models = matches!(props.model_sync_status, ModelSyncStatus::Syncing);
    let models_need_consent = is_mw
        && matches!(
            props.model_sync_status,
            ModelSyncStatus::Missing | ModelSyncStatus::Failed
        );

    let d_drag = dispatch.clone();
    let d_bp = dispatch.clone();
    let d_mw = dispatch.clone();
    let d_mdl = dispatch.clone();
    let d_ct = dispatch.clone();
    let d_pin = dispatch.clone();
    let d_cfg = dispatch.clone();
    let d_col = dispatch.clone();
    let d_close = dispatch.clone();

    type ClickHandler = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
    let mode_button = |id: &'static str,
                       label: &'static str,
                       active: bool,
                       on_click: ClickHandler| {
        let face = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(FONT_UI)
            .text_size(px(12.0))
            .line_height(px(16.0))
            .font_weight(if active {
                FontWeight::BOLD
            } else {
                FontWeight::SEMIBOLD
            })
            .text_color(if active {
                theme.text_ivory
            } else {
                theme.text_ash
            })
            .child(SharedString::from(label))
            .into_any_element();

        let tone = if active {
            BevelTone::CrimsonVelvetGold
        } else {
            BevelTone::DarkIron
        };

        panorama_bevel_control(
            id,
            BevelSpec::new(px(26.0), tone)
                .width(px(64.0))
                .active(active),
            theme,
            face,
            None,
            Some(move |ev: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                on_click(ev, w, cx);
            }),
        )
    };

    let track_border = if theme.is_draft_slate() {
        hex_alpha(0x283440, theme.alphas.border_alpha)
    } else {
        hex_alpha(0x362432, theme.alphas.border_alpha)
    };
    let mode_track = div()
        .h(px(30.0))
        .p(px(1.0))
        .bg(theme.well_obsidian)
        .border_1()
        .border_color(track_border)
        .rounded(px(1.0))
        .shadow(theme.well_inset_shadow())
        .flex()
        .items_center()
        .gap(px(2.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(mode_button(
            "top-mode-bp",
            tr(lang, UiKey::ModeBp),
            is_bp,
            Box::new(move |_, w, cx| d_bp(ChromeAction::SetMode(AppMode::DraftBp), w, cx)),
        ))
        .child(mode_button(
            "top-mode-mw",
            tr(lang, UiKey::ModeMidway),
            is_mw,
            Box::new(move |_, w, cx| d_mw(ChromeAction::SetMode(AppMode::Midway), w, cx)),
        ));

    // Right 5 square 24x24 bevel keys (3.0 DIP gap, 6.0 DIP right padding -> matches ct_floating_rect_dip)
    let ct_ext = if props.click_through {
        ExternalControlState {
            hovered: props.ct_hovered,
            pressed: props.ct_pressed,
            luminous_gold_rim: true,
        }
    } else {
        ExternalControlState::default()
    };

    let ct_btn = panorama_bevel_control(
        "top-btn-ct",
        BevelSpec::new(
            px(24.0),
            if props.click_through {
                BevelTone::RivetedBronzeActive
            } else {
                BevelTone::DarkIron
            },
        )
        .width(px(24.0))
        .active(props.click_through)
        .external(ct_ext),
        theme,
        topbar_icon(
            TopbarIcon::ClickThrough,
            if props.click_through {
                theme.accent_gold_coin
            } else {
                theme.text_sand
            },
        ),
        Some(ct_bounds_probe(false, props.on_ct_bounds.clone())),
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_ct(ChromeAction::ToggleClickThrough, w, cx);
        }),
    );

    let pin_btn = panorama_bevel_control(
        "top-btn-pin",
        BevelSpec::new(
            px(24.0),
            if props.pinned_topmost {
                BevelTone::RivetedBronzeActive
            } else {
                BevelTone::DarkIron
            },
        )
        .width(px(24.0))
        .active(props.pinned_topmost),
        theme,
        topbar_icon(
            TopbarIcon::PinTop,
            if props.pinned_topmost {
                theme.accent_gold_coin
            } else {
                theme.text_sand
            },
        ),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_pin(ChromeAction::TogglePinTop, w, cx);
        }),
    );

    let update_dot = if has_update_ready {
        Some(
            div()
                .absolute()
                .top(px(2.0))
                .right(px(2.0))
                .w(px(5.0))
                .h(px(5.0))
                .rounded(px(2.5))
                .bg(theme.accent_gold_coin)
                .into_any_element(),
        )
    } else {
        None
    };

    let cfg_btn = panorama_bevel_control(
        "top-btn-settings",
        BevelSpec::new(
            px(24.0),
            if props.settings_open {
                BevelTone::RivetedBronzeActive
            } else {
                BevelTone::DarkIron
            },
        )
        .width(px(24.0))
        .active(props.settings_open),
        theme,
        topbar_icon(
            TopbarIcon::Settings,
            if props.settings_open {
                theme.accent_gold_coin
            } else {
                theme.text_sand
            },
        ),
        update_dot,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_cfg(ChromeAction::ToggleSettings, w, cx);
        }),
    );

    let collapse_btn = panorama_bevel_control(
        "top-btn-collapse",
        BevelSpec::new(px(24.0), BevelTone::DarkIron).width(px(24.0)),
        theme,
        topbar_icon(TopbarIcon::Collapse, theme.text_sand),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_col(ChromeAction::ToggleCollapse, w, cx);
        }),
    );

    let close_btn = panorama_bevel_control(
        "top-btn-close",
        BevelSpec::new(px(24.0), BevelTone::Danger).width(px(24.0)),
        theme,
        topbar_icon(TopbarIcon::Close, theme.text_sand),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_close(ChromeAction::CloseApp, w, cx);
        }),
    );

    let right_tools = div()
        .flex()
        .items_center()
        .gap(px(3.0))
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(ct_btn)
        .child(pin_btn)
        .child(cfg_btn)
        .child(collapse_btn)
        .child(close_btn);

    let border_a = theme.alphas.border_alpha;

    let top_catchlight = if theme.catfood.material.uses_specular_top_rim {
        theme.specular_top
    } else if theme.is_draft_slate() {
        rgba_scaled(0x8EB4D820, theme.bar_alpha())
    } else {
        rgba_scaled(0xE896A422, theme.bar_alpha())
    };
    let brand_rim = if theme.is_draft_slate() {
        hex_alpha(0x38495B, border_a)
    } else {
        theme.line_subtle
    };
    let bottom_seam_dark = if theme.is_draft_slate() {
        hex_alpha(0x05080B, border_a)
    } else {
        hex_alpha(0x08050B, border_a)
    };
    let bottom_seam_accent = if theme.is_draft_slate() {
        rgba_scaled(0x3B4E6268, border_a)
    } else {
        rgba_scaled(0xB8935260, border_a)
    };

    // 38 DIP total = 1.0 top specular rim + 35.0 content row (center y = 2.0 + 1.0 + 17.5 = 20.5 ->
    // 24x24 button top = 8.5, matching ct_floating_rect_dip!) + 1.0 dark seam + 1.0 rim hairline.
    div()
        .w_full()
        .h(px(TOP_BAR_H))
        .flex_shrink_0()
        .bg(theme.topbar_surface())
        .shadow(theme.header_ambient_glow())
        .flex()
        .flex_col()
        .child(div().w_full().h(px(1.0)).bg(top_catchlight))
        .child(
            div()
                .w_full()
                .h(px(TOP_BAR_H - 3.0))
                .pl(px(8.0))
                .pr(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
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
                            div()
                                .w(px(22.0))
                                .h(px(22.0))
                                .p(px(1.0))
                                .bg(theme.socket_frame_black)
                                .border_1()
                                .border_color(brand_rim)
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    img(props.assets.brand_icon.clone())
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                        .child(mode_track)
                        .when(syncing_models, |el| {
                            el.child(
                                div()
                                    .h(px(22.0))
                                    .px(px(6.0))
                                    .rounded(px(1.0))
                                    .bg(theme.well_obsidian)
                                    .border_1()
                                    .border_color(theme.accent_brass_line)
                                    .flex()
                                    .items_center()
                                    .font_family(FONT_UI)
                                    .text_size(px(10.5))
                                    .text_color(theme.accent_gold_coin)
                                    .truncate()
                                    .child(SharedString::from(tr(lang, UiKey::SyncingModels))),
                            )
                        })
                        .when(models_need_consent, |el| {
                            let d_mdl = d_mdl.clone();
                            el.child(
                                div()
                                    .max_w(px(142.0))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(panorama_bevel_control(
                                        "top-models-pill",
                                        BevelSpec::new(px(22.0), BevelTone::BuyableGold),
                                        theme,
                                        div()
                                            .px(px(6.0))
                                            .font_family(FONT_UI)
                                            .text_size(px(10.5))
                                            .line_height(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.accent_gold_coin)
                                            .truncate()
                                            .child(SharedString::from(format!(
                                                "↓ {}",
                                                tr(lang, UiKey::StatusModelMissing)
                                            )))
                                            .into_any_element(),
                                        None,
                                        Some(
                                            move |_: &gpui::ClickEvent,
                                                  w: &mut Window,
                                                  cx: &mut App| {
                                                d_mdl(ChromeAction::DownloadModels, w, cx);
                                            },
                                        ),
                                    )),
                            )
                        }),
                )
                .child(right_tools),
        )
        .child(div().w_full().h(px(1.0)).bg(bottom_seam_dark))
        .child(div().w_full().h(px(1.0)).bg(bottom_seam_accent))
}

/// Dual-form collapsed strip (`184×36` standard or `280×84` Midway combat guide).
/// Strictly hosts ONLY `[ClickThrough 38×22]` and `[Expand 22×22]` (ZERO Close button).
/// When `click_through == true`, `[Expand]` is visually locked `Disabled` (`opacity 0.38`) and
/// Window 3 covers ONLY `[ClickThrough]` so clicks on `[Expand]` pass 100% through to Dota 2.
#[allow(clippy::too_many_arguments)]
pub fn render_collapsed_strip<F>(
    _lang: Language,
    click_through: bool,
    ct_hovered: bool,
    ct_pressed: bool,
    on_ct_bounds: Option<CtBoundsCallback>,
    midway_title: Option<String>,
    midway_arch: Option<String>,
    midway_guide: Option<String>,
    assets: &Arc<GpuiAssetCache>,
    theme: &PanoramaTheme,
    dispatch: F,
) -> Div
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let d_drag = dispatch.clone();
    let d_ct = dispatch.clone();
    let d_exp = dispatch.clone();

    let ct_ext = if click_through {
        ExternalControlState {
            hovered: ct_hovered,
            pressed: ct_pressed,
            luminous_gold_rim: true,
        }
    } else {
        ExternalControlState::default()
    };

    let ct_btn = panorama_bevel_control(
        "strip-btn-ct",
        BevelSpec::new(
            px(22.0),
            if click_through {
                BevelTone::RivetedBronzeActive
            } else {
                BevelTone::DarkIron
            },
        )
        .width(px(38.0))
        .active(click_through)
        .external(ct_ext),
        theme,
        topbar_icon(
            TopbarIcon::ClickThrough,
            if click_through {
                theme.accent_gold_coin
            } else {
                theme.text_sand
            },
        ),
        Some(ct_bounds_probe(true, on_ct_bounds)),
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_ct(ChromeAction::ToggleClickThrough, w, cx);
        }),
    );

    let expand_btn = panorama_bevel_control(
        "strip-btn-expand",
        BevelSpec::new(px(22.0), BevelTone::DarkIron)
            .width(px(22.0))
            .disabled(click_through)
            .disabled_opacity(0.38),
        theme,
        topbar_icon(TopbarIcon::Expand, theme.text_sand),
        None,
        if click_through {
            None
        } else {
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_exp(ChromeAction::ToggleCollapse, w, cx);
            })
        },
    );

    let has_guide = midway_guide
        .as_deref()
        .is_some_and(|g| !g.trim().is_empty());

    let title_str = midway_title.unwrap_or_else(|| "DBT".to_string());

    // Top beam is strictly 32.0 DIP tall in BOTH forms (y = 2..34, center = 18.0 -> 22px btn y = 7.0)
    let top_row = div()
        .w_full()
        .h(px(COLLAPSED_TOP_ROW_H_DIP))
        .pl(px(6.0))
        .pr(px(5.0))
        .bg(theme.topbar_surface())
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
                        .w(px(18.0))
                        .h(px(18.0))
                        .object_fit(ObjectFit::Contain)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .font_family(FONT_DISPLAY)
                        .text_size(px(if has_guide { 12.5 } else { 12.0 }))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_ivory)
                        .flex_shrink_0()
                        .child(SharedString::from(title_str)),
                )
                .when(has_guide, |el| {
                    el.when_some(midway_arch.filter(|a| !a.trim().is_empty()), |el, arch| {
                        el.child(
                            div()
                                .min_w(px(0.0))
                                .font_family(FONT_UI)
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .text_color(theme.text_sand)
                                .truncate()
                                .child(SharedString::from(arch)),
                        )
                    })
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .flex_shrink_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(ct_btn)
                .child(expand_btn),
        );

    let mut strip = div()
        .size_full()
        .flex()
        .flex_col()
        .justify_start()
        .child(top_row);

    if let Some(guide) = midway_guide {
        if !guide.trim().is_empty() {
            strip = strip
                .child(div().w_full().h(px(1.0)).bg(theme.frame_inner_groove))
                .child(
                    div()
                        .w_full()
                        .flex_1()
                        .min_h(px(0.0))
                        .px(px(8.0))
                        .py(px(3.5))
                        .flex()
                        .items_start()
                        .gap(px(6.0))
                        .overflow_hidden()
                        .child(
                            div()
                                .w(px(2.0))
                                .h(px(37.0))
                                .mt(px(1.0))
                                .rounded(px(1.0))
                                .bg(theme.accent_gold_crown)
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .max_h(px(39.0))
                                .font_family(FONT_UI)
                                .text_size(px(10.0))
                                .line_height(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_sand)
                                .overflow_hidden()
                                .child(SharedString::from(guide)),
                        ),
                );
        }
    }

    strip
}

/// Anchored high-occlusion (`>= 0.96`) 248 DIP mode-isolated Settings popover.
/// - Draft BP mode: Refresh Winrate Data + Clear Current Draft + common controls.
/// - Midway mode: Combat Auto-Collapse + Reset Match View (keeps stars) + common controls.
/// - Zero redundant third update button (updates live in Top Bar one-click pill & About modal).
#[allow(clippy::too_many_arguments)]
pub fn render_settings_popover<F>(
    lang: Language,
    mode: AppMode,
    lang_pref: LanguagePref,
    opacity: OpacityPreset,
    click_through: bool,
    pinned_topmost: bool,
    combat_auto_collapse: bool,
    theme: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let pt = theme.for_popover();
    let well_border = if pt.is_draft_slate() {
        hex_alpha(0x283645, 0.98)
    } else {
        hex_alpha(0x282034, 0.98)
    };
    let divider_color = if pt.is_draft_slate() {
        hex_alpha(0x2E3D4D, 0.85)
    } else {
        hex_alpha(0x4E3D2A, 0.85)
    };

    let d_close = dispatch.clone();
    let d_ct = dispatch.clone();
    let d_pin = dispatch.clone();
    let d_combat = dispatch.clone();
    let d_reset = dispatch.clone();
    let d_refresh = dispatch.clone();
    let d_about = dispatch.clone();
    let d_auto_lang = dispatch.clone();

    // 1. Opacity 3-segment sunken obsidian track (26 DIP)
    let opacity_buttons = OpacityPreset::ALL.into_iter().map(|preset| {
        let active = preset == opacity;
        let d = dispatch.clone();
        let label = preset.label(lang);
        panorama_bevel_control(
            SharedString::from(format!("cfg-op-{preset:?}")),
            BevelSpec::new(
                px(22.0),
                if active {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .flex_1()
            .active(active),
            &pt,
            div()
                .font_family(FONT_UI)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { pt.text_ivory } else { pt.text_ash })
                .child(SharedString::from(label))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d(ChromeAction::SetOpacity(preset), w, cx);
            }),
        )
    });

    // 2. Shell quick toggles: Click-Through + Always on Top (2-col row)
    let shell_toggles_row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(panorama_bevel_control(
            "cfg-ct-toggle",
            BevelSpec::new(
                px(24.0),
                if click_through {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .flex_1()
            .active(click_through),
            &pt,
            div()
                .px(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .child(topbar_icon(
                    TopbarIcon::ClickThrough,
                    if click_through {
                        pt.accent_gold_coin
                    } else {
                        pt.text_sand
                    },
                ))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(if click_through {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if click_through {
                            pt.text_ivory
                        } else {
                            pt.text_sand
                        })
                        .truncate()
                        .child(SharedString::from(tr(lang, UiKey::ClickThrough))),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_ct(ChromeAction::ToggleClickThrough, w, cx);
            }),
        ))
        .child(panorama_bevel_control(
            "cfg-pin-toggle",
            BevelSpec::new(
                px(24.0),
                if pinned_topmost {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .flex_1()
            .active(pinned_topmost),
            &pt,
            div()
                .px(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .child(topbar_icon(
                    TopbarIcon::PinTop,
                    if pinned_topmost {
                        pt.accent_gold_coin
                    } else {
                        pt.text_sand
                    },
                ))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(if pinned_topmost {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if pinned_topmost {
                            pt.text_ivory
                        } else {
                            pt.text_sand
                        })
                        .truncate()
                        .child(SharedString::from(tr(lang, UiKey::PinTop))),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_pin(ChromeAction::TogglePinTop, w, cx);
            }),
        ));

    // 3. Language: full-width Follow System (24 DIP) + 2x5 bevel grid (24 DIP)
    let is_auto = lang_pref.is_auto();
    let auto_lang_btn = panorama_bevel_control(
        "cfg-lang-auto",
        BevelSpec::new(
            px(24.0),
            if is_auto {
                BevelTone::RivetedBronzeActive
            } else {
                BevelTone::DarkIron
            },
        )
        .active(is_auto),
        &pt,
        div()
            .font_family(FONT_UI)
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(if is_auto {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if is_auto { pt.text_ivory } else { pt.text_sand })
            .child(SharedString::from(tr(lang, UiKey::LanguageFollowSystem)))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_auto_lang(ChromeAction::SetLanguage(LanguagePref::Auto), w, cx);
        }),
    );

    let mut lang_rows = div().flex().flex_col().gap(px(4.0));
    for chunk in Language::DISPLAY_ORDER.chunks(2) {
        let mut row = div().w_full().flex().items_center().gap(px(4.0));
        for &opt in chunk {
            let active = lang_pref == LanguagePref::Fixed(opt);
            let d = dispatch.clone();
            row = row.child(panorama_bevel_control(
                SharedString::from(format!("cfg-lang-{}", opt.code())),
                BevelSpec::new(
                    px(24.0),
                    if active {
                        BevelTone::RivetedBronzeActive
                    } else {
                        BevelTone::DarkIron
                    },
                )
                .flex_1()
                .active(active),
                &pt,
                div()
                    .px(px(4.0))
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active { pt.text_ivory } else { pt.text_sand })
                    .truncate()
                    .child(SharedString::from(opt.native_label()))
                    .into_any_element(),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d(ChromeAction::SetLanguage(LanguagePref::Fixed(opt)), w, cx);
                }),
            ));
        }
        lang_rows = lang_rows.child(row);
    }

    // 4. Midway-only combat auto-collapse mechanical switch
    let mechanical_switch = div()
        .w(px(30.0))
        .h(px(16.0))
        .p(px(1.0))
        .rounded(px(1.0))
        .bg(pt.well_obsidian)
        .border_1()
        .border_color(if combat_auto_collapse {
            pt.accent_gold_rim
        } else {
            well_border
        })
        .shadow(pt.well_inset_shadow())
        .flex()
        .items_center()
        .when(combat_auto_collapse, |el| el.justify_end())
        .flex_shrink_0()
        .child(
            div()
                .w(px(13.0))
                .h(px(12.0))
                .rounded(px(1.0))
                .bg(if combat_auto_collapse {
                    linear_gradient(
                        180.0,
                        linear_color_stop(hex_alpha(0x8B6D48, 1.0), 0.0),
                        linear_color_stop(hex_alpha(0x5A442B, 1.0), 1.0),
                    )
                } else {
                    linear_gradient(
                        180.0,
                        linear_color_stop(hex_alpha(0x362E42, 1.0), 0.0),
                        linear_color_stop(hex_alpha(0x211B2A, 1.0), 1.0),
                    )
                })
                .border_t_1()
                .border_color(if combat_auto_collapse {
                    hex_alpha(0xCFA868, 1.0)
                } else {
                    hex_alpha(0x4E445C, 1.0)
                })
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(4.0))
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(if combat_auto_collapse {
                            pt.text_emerald_bright
                        } else {
                            pt.text_muted
                        }),
                ),
        );

    let combat_row = panorama_bevel_control(
        "cfg-combat-toggle",
        BevelSpec::new(px(28.0), BevelTone::DarkIron),
        &pt,
        div()
            .w_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pt.text_ivory)
                    .truncate()
                    .child(SharedString::from(tr(lang, UiKey::CombatAutoCollapse))),
            )
            .child(mechanical_switch)
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_combat(ChromeAction::ToggleCombatAutoCollapse, w, cx);
        }),
    );

    type ActionClick = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
    let action_row = |id: &'static str,
                      label: String,
                      tone: BevelTone,
                      show_chevron: bool,
                      on_click: ActionClick| {
        let fg = if matches!(tone, BevelTone::BuyableGold) {
            pt.accent_gold_coin
        } else {
            pt.text_ivory
        };
        panorama_bevel_control(
            id,
            BevelSpec::new(px(26.0), tone),
            &pt,
            div()
                .w_full()
                .px(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .truncate()
                        .child(SharedString::from(label)),
                )
                .when(show_chevron, |el| {
                    el.child(chevron_icon(10.0, 10.0, ChevronDir::Right, pt.text_ash))
                })
                .into_any_element(),
            None,
            Some(move |ev: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                on_click(ev, w, cx);
            }),
        )
    };

    let mode_actions = if mode == AppMode::DraftBp {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(action_row(
                "cfg-refresh-meta",
                tr(lang, UiKey::RefreshMeta).to_string(),
                BevelTone::DarkIron,
                false,
                Box::new(move |_, w, cx| d_refresh(ChromeAction::RefreshMeta, w, cx)),
            ))
            .child(action_row(
                "cfg-reset",
                tr(lang, UiKey::DraftClearPicks).to_string(),
                BevelTone::Danger,
                false,
                Box::new(move |_, w, cx| d_reset(ChromeAction::ResetPanel, w, cx)),
            ))
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(combat_row)
            .child(action_row(
                "cfg-reset",
                tr(lang, UiKey::ResetPanel).to_string(),
                BevelTone::Danger,
                false,
                Box::new(move |_, w, cx| d_reset(ChromeAction::ResetPanel, w, cx)),
            ))
    };

    div()
        .id("settings-backdrop")
        .absolute()
        .top(px(TOP_BAR_H))
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .bg(rgba(0x05040878))
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            d_close(ChromeAction::CloseSettings, w, cx);
        })
        .child(
            div()
                .relative()
                .ml_auto()
                .mt(px(2.0))
                .mr(px(4.0))
                .w(px(248.0))
                .p(px(1.0))
                .bg(pt.frame_outer_seal)
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .relative()
                        .w_full()
                        .bg(pt.popover_surface())
                        .border_t_1()
                        .border_l_1()
                        .border_r_1()
                        .border_b_1()
                        .border_color(pt.frame_brass_top)
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .font_family(FONT_UI)
                        .child(top_corner_rivets_overlay(8.0, 8.0, 3.8, pt))
                        // Opacity
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .pl(px(8.0))
                                        .text_size(px(11.0))
                                        .line_height(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pt.text_ivory)
                                        .child(SharedString::from(tr(lang, UiKey::OpacityLabel))),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(26.0))
                                        .p(px(1.0))
                                        .bg(pt.well_obsidian)
                                        .border_1()
                                        .border_color(well_border)
                                        .rounded(px(1.0))
                                        .shadow(pt.well_inset_shadow())
                                        .flex()
                                        .items_center()
                                        .gap(px(2.0))
                                        .children(opacity_buttons),
                                ),
                        )
                        // Quick shell toggles (Click-Through + Pin on Top)
                        .child(shell_toggles_row)
                        // Language
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .line_height(px(15.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pt.text_ivory)
                                        .child(SharedString::from(tr(lang, UiKey::LanguageLabel))),
                                )
                                .child(auto_lang_btn)
                                .child(lang_rows),
                        )
                        // Divider + Mode-isolated actions
                        .child(div().w_full().h(px(1.0)).bg(divider_color))
                        .child(mode_actions)
                        // Divider + About
                        .child(div().w_full().h(px(1.0)).bg(divider_color))
                        .child(action_row(
                            "cfg-about",
                            tr(lang, UiKey::AboutApp).to_string(),
                            BevelTone::DarkIron,
                            true,
                            Box::new(move |_, w, cx| d_about(ChromeAction::OpenAbout, w, cx)),
                        )),
                )
                .with_animation(
                    "settings-popover-enter",
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
        .into_any_element()
}

/// Centered high-occlusion (`>= 0.96`) 388 DIP Four-Quadrant About & Upstream Credits modal.
/// Opened exclusively via Settings -> About (never auto-popped by top-bar update clicks).
pub fn render_about_modal<F>(
    lang: Language,
    update_state: &UpdateState,
    assets: &Arc<GpuiAssetCache>,
    theme: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let pt = theme.for_popover();
    let well_border = if pt.is_draft_slate() {
        hex_alpha(0x283645, 0.95)
    } else {
        hex_alpha(0x3E3022, 0.95)
    };
    let divider_color = if pt.is_draft_slate() {
        hex_alpha(0x2E3D4D, 0.75)
    } else {
        hex_alpha(0x4E3D2A, 0.75)
    };

    let d_bg = dispatch.clone();
    let d_x = dispatch.clone();
    let d_close = dispatch.clone();
    let d_gh = dispatch.clone();
    let d_issues = dispatch.clone();
    let d_upd = dispatch.clone();

    let version_str = format!("v{}", env!("CARGO_PKG_VERSION"));
    let has_upd = matches!(update_state, UpdateState::Available(_));
    let is_busy = update_state.is_busy();

    let upd_btn_text: String = match update_state {
        UpdateState::Downloading { .. } => format!(
            "{} {}%",
            tr(lang, UiKey::DownloadingUpdate),
            update_state.progress_percent().unwrap_or(0)
        ),
        _ => update_state.drawer_button_label_i18n(lang),
    };

    let notes_body: AnyElement = match update_state {
        UpdateState::Available(m) => {
            let text = if m.notes.trim().is_empty() {
                tr(lang, UiKey::AboutNoNotes).to_string()
            } else {
                m.notes.clone()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(pt.accent_gold_coin)
                        .child(SharedString::from(format!("v{}", m.version))),
                )
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.0))
                        .line_height(px(14.0))
                        .text_color(pt.text_sand)
                        .child(SharedString::from(text)),
                )
                .into_any_element()
        }
        UpdateState::Downloading { .. } => {
            let pct = update_state.progress_percent().unwrap_or(0);
            let frac = (pct as f32 / 100.0).clamp(0.0, 1.0);
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(FONT_UI)
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(pt.text_ivory)
                                .child(SharedString::from(tr(lang, UiKey::DownloadingUpdate))),
                        )
                        .child(
                            div()
                                .font_family(FONT_NUM)
                                .font_features(tnum_features())
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(pt.accent_gold_coin)
                                .child(SharedString::from(format!("{pct}%"))),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(8.0))
                        .p(px(1.0))
                        .rounded(px(1.0))
                        .bg(hex_alpha(0x07050A, 1.0))
                        .border_1()
                        .border_color(well_border)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(frac))
                                .bg(linear_gradient(
                                    90.0,
                                    linear_color_stop(hex_alpha(0xB88E3C, 1.0), 0.0),
                                    linear_color_stop(hex_alpha(0xF2C45A, 1.0), 1.0),
                                )),
                        ),
                )
                .into_any_element()
        }
        UpdateState::Checking => div()
            .font_family(FONT_UI)
            .text_size(px(10.0))
            .line_height(px(14.0))
            .text_color(pt.text_sand)
            .child(SharedString::from(tr(lang, UiKey::CheckingUpdates)))
            .into_any_element(),
        UpdateState::Installing => div()
            .font_family(FONT_UI)
            .text_size(px(10.0))
            .line_height(px(14.0))
            .text_color(pt.accent_gold_coin)
            .child(SharedString::from(tr(lang, UiKey::UpdateInstallingRestart)))
            .into_any_element(),
        UpdateState::UpToDate => div()
            .font_family(FONT_UI)
            .text_size(px(10.0))
            .line_height(px(14.0))
            .text_color(pt.text_emerald_soft)
            .child(SharedString::from(tr(lang, UiKey::AboutUpToDate)))
            .into_any_element(),
        UpdateState::Failed(msg) => div()
            .font_family(FONT_UI)
            .text_size(px(10.0))
            .line_height(px(14.0))
            .text_color(pt.text_dire_red)
            .child(SharedString::from(msg.clone()))
            .into_any_element(),
        UpdateState::Idle => div()
            .font_family(FONT_UI)
            .text_size(px(10.0))
            .line_height(px(14.0))
            .text_color(pt.text_sand)
            .child(SharedString::from(tr(lang, UiKey::AboutNoNotes)))
            .into_any_element(),
    };

    let close_x_btn = panorama_bevel_control(
        "about-btn-x",
        BevelSpec::new(px(24.0), BevelTone::Danger).width(px(24.0)),
        &pt,
        topbar_icon(TopbarIcon::Close, pt.text_sand),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_x(ChromeAction::CloseAbout, w, cx);
        }),
    );

    let update_btn = panorama_bevel_control(
        "about-btn-update",
        BevelSpec::new(
            px(24.0),
            if has_upd {
                BevelTone::BuyableGold
            } else {
                BevelTone::DarkIron
            },
        )
        .disabled(is_busy),
        &pt,
        div()
            .px(px(8.0))
            .font_family(FONT_UI)
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(if has_upd {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if has_upd {
                pt.accent_gold_coin
            } else {
                pt.text_ivory
            })
            .truncate()
            .child(SharedString::from(upd_btn_text))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_upd(ChromeAction::TriggerUpdate, w, cx);
        }),
    );

    let github_btn = panorama_bevel_control(
        "about-btn-github",
        BevelSpec::new(px(24.0), BevelTone::DarkIron),
        &pt,
        div()
            .w_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pt.text_ivory)
                    .truncate()
                    .child(SharedString::from(tr(lang, UiKey::AboutOpenGithub))),
            )
            .child(topbar_icon(TopbarIcon::ExternalLink, pt.accent_gold_rim))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_gh(ChromeAction::OpenGithub, w, cx);
        }),
    );

    let feedback_btn = panorama_bevel_control(
        "about-btn-issues",
        BevelSpec::new(px(24.0), BevelTone::DarkIron),
        &pt,
        div()
            .w_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pt.text_ivory)
                    .truncate()
                    .child(SharedString::from(tr(lang, UiKey::AboutFeedbackLabel))),
            )
            .child(topbar_icon(TopbarIcon::ExternalLink, pt.text_ash))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_issues(ChromeAction::OpenUrl(DBT_ISSUES_URL), w, cx);
        }),
    );

    let close_btn = panorama_bevel_control(
        "about-btn-close",
        BevelSpec::new(px(24.0), BevelTone::DarkIron),
        &pt,
        div()
            .px(px(10.0))
            .font_family(FONT_UI)
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(pt.text_sand)
            .child(SharedString::from(tr(lang, UiKey::AboutClose)))
            .into_any_element(),
        None,
        Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
            d_close(ChromeAction::CloseAbout, w, cx);
        }),
    );

    let credit_link = |id: &'static str, title: &'static str, sub: &'static str, url: &'static str| {
        let d = dispatch.clone();
        let has_sub = !sub.is_empty();
        let row_h = if has_sub { px(32.0) } else { px(23.0) };
        panorama_bevel_control(
            id,
            BevelSpec::new(row_h, BevelTone::DarkIron),
            &pt,
            div()
                .w_full()
                .px(px(6.5))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(1.0))
                        .child(
                            div()
                                .font_family(FONT_UI)
                                .text_size(px(10.0))
                                .line_height(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(pt.text_ivory)
                                .whitespace_nowrap()
                                .child(title),
                        )
                        .when(has_sub, |el| {
                            el.child(
                                div()
                                    .font_family(FONT_UI)
                                    .text_size(px(9.0))
                                    .line_height(px(11.5))
                                    .text_color(pt.text_ash)
                                    .whitespace_nowrap()
                                    .child(sub),
                            )
                        }),
                )
                .child(topbar_icon(TopbarIcon::ExternalLink, pt.accent_gold_rim))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d(ChromeAction::OpenUrl(url), w, cx);
            }),
        )
    };

    let quadrant_header = |title: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(diamond_emblem(5.0, pt.accent_gold_rim))
            .child(
                div()
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(pt.text_ivory)
                    .truncate()
                    .child(SharedString::from(title)),
            )
            .child(div().flex_1().h(px(1.0)).bg(divider_color))
    };

    let kv_row = |label: &'static str, value: String, value_color: gpui::Hsla, numeric: bool| {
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
                    .line_height(px(14.0))
                    .text_color(pt.text_muted)
                    .child(SharedString::from(label)),
            )
            .child(
                div()
                    .font_family(if numeric { FONT_NUM } else { FONT_UI })
                    .when(numeric, |d| d.font_features(tnum_features()))
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(value_color)
                    .truncate()
                    .child(SharedString::from(value)),
            )
    };

    let q1_status_text = match update_state {
        UpdateState::Available(m) => {
            format!("{} v{}", tr(lang, UiKey::StatusUpdateFound), m.version)
        }
        UpdateState::Idle | UpdateState::UpToDate => tr(lang, UiKey::AboutUpToDate).to_string(),
        _ => update_state.drawer_status_text_i18n(lang),
    };

    // Quadrant 1 (Top-Left): Identity, Version, Author & License
    let q1_identity = div()
        .flex_1()
        .min_w(px(0.0))
        .p(px(8.0))
        .bg(pt.well_obsidian)
        .border_1()
        .border_color(well_border)
        .rounded(px(1.0))
        .shadow(pt.well_inset_shadow())
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(quadrant_header(tr(lang, UiKey::AboutVersion)))
        .child(kv_row(
            tr(lang, UiKey::AboutVersion),
            version_str,
            pt.accent_gold_coin,
            true,
        ))
        .child(kv_row(
            tr(lang, UiKey::AboutAuthorLabel),
            "RinChan".to_string(),
            pt.text_ivory,
            false,
        ))
        .child(kv_row(
            tr(lang, UiKey::AboutLicense),
            "MIT".to_string(),
            pt.text_ivory,
            false,
        ))
        .child(
            div()
                .mt(px(2.0))
                .pt(px(4.0))
                .border_t_1()
                .border_color(divider_color)
                .font_family(FONT_UI)
                .text_size(px(9.5))
                .line_height(px(13.0))
                .text_color(if has_upd {
                    pt.accent_gold_crown
                } else {
                    pt.text_emerald_soft
                })
                .truncate()
                .child(SharedString::from(q1_status_text)),
        );

    // Quadrant 2 (Top-Right): Release Notes & Self-Update Action
    let q2_update = div()
        .flex_1()
        .min_w(px(0.0))
        .p(px(8.0))
        .bg(pt.well_obsidian)
        .border_1()
        .border_color(well_border)
        .rounded(px(1.0))
        .shadow(pt.well_inset_shadow())
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(quadrant_header(tr(lang, UiKey::AboutReleaseNotes)))
                .child(
                    div()
                        .min_h(px(44.0))
                        .max_h(px(72.0))
                        .overflow_hidden()
                        .child(notes_body),
                ),
        )
        .child(update_btn);

    // Quadrant 3 (Bottom-Left): Bundled Open-Source Software vs Public Community References
    let sub_heading = |label: &'static str| {
        div()
            .text_size(px(9.0))
            .line_height(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(pt.text_sand)
            .child(SharedString::from(label))
    };

    let q3_credits = div()
        .flex_1()
        .min_w(px(0.0))
        .p(px(8.0))
        .bg(pt.well_obsidian)
        .border_1()
        .border_color(well_border)
        .rounded(px(1.0))
        .shadow(pt.well_inset_shadow())
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(quadrant_header(tr(lang, UiKey::AboutAcknowledgmentsTitle)))
        .child(sub_heading(tr(lang, UiKey::AboutOpenSourceHeading)))
        .child(credit_link(
            "about-credit-mom-plus",
            "Midway of Madness Plus",
            "Umid Sodikov · MIT",
            UPSTREAM_MOM_PLUS_URL,
        ))
        .child(sub_heading(tr(lang, UiKey::AboutPublicDataHeading)))
        .child(credit_link(
            "about-credit-dc-brain",
            "DC Build Brain",
            "Public Stats",
            UPSTREAM_DC_BUILD_BRAIN_URL,
        ))
        .child(credit_link(
            "about-credit-mom-wiki",
            "Midway of Madness Wiki",
            "wiki.gg",
            UPSTREAM_MOM_WIKI_URL,
        ))
        .child(credit_link(
            "about-credit-opendota",
            "OpenDota",
            "Public API",
            UPSTREAM_OPENDOTA_URL,
        ));

    // Quadrant 4 (Bottom-Right): Open-Source Repo, Feedback & Close
    let q4_links = div()
        .flex_1()
        .min_w(px(0.0))
        .p(px(8.0))
        .bg(pt.well_obsidian)
        .border_1()
        .border_color(well_border)
        .rounded(px(1.0))
        .shadow(pt.well_inset_shadow())
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(5.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(quadrant_header(tr(lang, UiKey::AboutFeedbackLabel)))
                .child(github_btn)
                .child(feedback_btn),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .child(close_btn),
        );

    div()
        .id("about-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x050408B4))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            d_bg(ChromeAction::CloseAbout, w, cx);
        })
        .child(
            div()
                .relative()
                .w(px(432.0))
                .p(px(OUTER_MOLDING_DIP))
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .w_full()
                        .bg(pt.popover_surface())
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .font_family(FONT_UI)
                        // Header
                        .child(
                            div()
                                .w_full()
                                .min_h(px(38.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.0))
                                        .child(
                                            div()
                                                .w(px(32.0))
                                                .h(px(32.0))
                                                .p(px(1.0))
                                                .bg(pt.socket_frame_black)
                                                .border_1()
                                                .border_color(pt.accent_gold_rim)
                                                .flex_shrink_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    img(assets.brand_icon.clone())
                                                        .w(px(30.0))
                                                        .h(px(30.0))
                                                        .object_fit(ObjectFit::Contain),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .font_family(FONT_DISPLAY)
                                                        .text_size(px(14.0))
                                                        .line_height(px(18.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(pt.text_ivory)
                                                        .child("Dota 2 Build Tracker"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .line_height(px(13.5))
                                                        .text_color(pt.text_sand)
                                                        .child(SharedString::from(tr(
                                                            lang,
                                                            UiKey::AboutSubtitle,
                                                        ))),
                                                ),
                                        ),
                                )
                                .child(close_x_btn),
                        )
                        // Top 2 Quadrants: Q1 Identity & Version | Q2 Update & Release Notes
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_stretch()
                                .gap(px(8.0))
                                .child(q1_identity)
                                .child(q2_update),
                        )
                        // Bottom 2 Quadrants: Q3 Upstream Acknowledgments | Q4 Repo & Feedback
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_stretch()
                                .gap(px(8.0))
                                .child(q3_credits)
                                .child(q4_links),
                        )
                        // Unofficial Fan Tool & Valve Corporation Disclaimer
                        .child(
                            div()
                                .w_full()
                                .pt(px(4.0))
                                .border_t_1()
                                .border_color(well_border)
                                .text_size(px(9.0))
                                .line_height(px(12.5))
                                .text_color(pt.text_sand)
                                .child(SharedString::from(tr(lang, UiKey::AboutValveDisclaimer))),
                        ),
                )
                .child(outer_shell_molding_overlay(pt))
                .with_animation(
                    "about-modal-enter",
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
        .into_any_element()
}

/// Shared 22 DIP sunken dark-iron status footer strip (`DIVERGE_DESIGN.md` §2.1).
/// Hosts the live connection indicator on the left and the version slot on the right;
/// when a newer release is discovered (`UpdateState::Available`),
/// lights up a clickable in-place update prompt directly in the version slot (zero popup,
/// zero silent auto-download).
pub fn render_footer_status<F>(
    lang: Language,
    live_connected: bool,
    status_left: &str,
    toast: Option<&str>,
    update_state: &UpdateState,
    theme: &PanoramaTheme,
    dispatch: F,
) -> Div
where
    F: Fn(ChromeAction, &mut Window, &mut App) + Clone + 'static,
{
    let pulse_dot = div()
        .w(px(6.0))
        .h(px(6.0))
        .rounded(px(3.0))
        .when(live_connected, |el| el.bg(theme.online_emerald))
        .when(!live_connected, |el| {
            el.border_1().border_color(theme.accent_gold_rim)
        })
        .flex_shrink_0();

    let footer_border = if theme.is_draft_slate() {
        hex_alpha(0x232F3B, theme.alphas.border_alpha)
    } else {
        hex_alpha(0x2D2234, theme.alphas.border_alpha)
    };

    let right_slot: AnyElement = match update_state {
        UpdateState::Available(manifest) => {
            let label = update_state
                .short_badge_label_i18n(lang)
                .unwrap_or_else(|| {
                    format!(
                        "↑ {}",
                        crate::core::i18n::format_update_to_version(lang, &manifest.version)
                    )
                });
            let ca = theme.alphas.card_alpha;
            let ba = theme.alphas.border_alpha;
            let rest_bg = linear_gradient(
                180.0,
                linear_color_stop(rgba_scaled(0x52391CE8, ca), 0.0),
                linear_color_stop(rgba_scaled(0x312011EE, ca), 1.0),
            );
            let hover_bg = linear_gradient(
                180.0,
                linear_color_stop(rgba_scaled(0x6B4B24F4, ca), 0.0),
                linear_color_stop(rgba_scaled(0x422B16F6, ca), 1.0),
            );
            let press_bg = rgba_scaled(0x23160CF4, ca);
            let hover_border = rgba_scaled(0xF5CE74D8, ba);
            let d_upd = dispatch;
            let mut btn = div()
                .id("footer-version-update-btn")
                .h(px(17.0))
                .px(px(6.5))
                .rounded(px(2.0))
                .bg(rest_bg)
                .border_1()
                .border_color(rgba_scaled(0xD8AA56A8, ba))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(3.5))
                .child(
                    div()
                        .w(px(5.0))
                        .h(px(5.0))
                        .rounded(px(2.5))
                        .bg(theme.accent_gold_coin)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .font_family(FONT_UI)
                        .font_features(tnum_features())
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent_gold_coin)
                        .whitespace_nowrap()
                        .child(SharedString::from(label)),
                );
            if !theme.click_through {
                btn = btn
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg).border_color(hover_border))
                    .active(move |s| s.bg(press_bg).pt(px(0.5)))
                    .on_click(move |_, w, cx| {
                        d_upd(ChromeAction::TriggerUpdate, w, cx);
                    });
            }
            btn.into_any_element()
        }
        UpdateState::Downloading { .. } => {
            let pct = update_state.progress_percent().unwrap_or(0);
            div()
                .font_family(FONT_NUM)
                .font_features(tnum_features())
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.accent_gold_coin)
                .whitespace_nowrap()
                .child(SharedString::from(format!(
                    "{} {pct}%",
                    tr(lang, UiKey::DownloadingUpdate)
                )))
                .into_any_element()
        }
        UpdateState::Installing => div()
            .font_family(FONT_UI)
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.accent_gold_coin)
            .whitespace_nowrap()
            .child(SharedString::from(tr(lang, UiKey::InstallingUpdate)))
            .into_any_element(),
        _ => {
            let right_text = if let Some(t) = toast {
                t.to_string()
            } else {
                format!("v{}", env!("CARGO_PKG_VERSION"))
            };
            div()
                .font_family(FONT_NUM)
                .font_features(tnum_features())
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if toast.is_some() {
                    theme.text_sand
                } else {
                    theme.text_ash
                })
                .truncate()
                .child(SharedString::from(right_text))
                .into_any_element()
        }
    };

    div()
        .w_full()
        .h(px(STATUS_BAR_H_DIP))
        .flex_shrink_0()
        .bg(theme.statusbar_surface())
        .border_t_1()
        .border_color(footer_border)
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(pulse_dot)
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_ash)
                        .truncate()
                        .child(SharedString::from(status_left.to_string())),
                ),
        )
        .child(right_slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ct_floating_rect_matches_shell_inset_and_never_overlaps_expand() {
        // Expanded real client width 444 DIP (460 outer minus 2x8 WS_THICKFRAME invisible borders):
        // OUTER_MOLDING_DIP = 2.0, right_pad = 6.0, 4 keys * (24 + 3) = 108 -> right_inset = 116.0
        let exp_444 = ct_floating_rect_dip(444.0, false);
        assert_eq!(exp_444.left, 304.0);
        assert_eq!(exp_444.right, 328.0);
        assert_eq!(exp_444.top, 8.5);
        assert_eq!(exp_444.bottom, 32.5);

        // Full 460 DIP client width (borderless)
        let exp_460 = ct_floating_rect_dip(460.0, false);
        assert_eq!(exp_460.left, 320.0);
        assert_eq!(exp_460.right, 344.0);
        assert_eq!(exp_460.top, 8.5);
        assert_eq!(exp_460.bottom, 32.5);

        // Standard collapsed (168 DIP real client width when 184 outer - 16 NC border):
        // right side has ONLY [CT 38x22] gap 4 [Expand 22x22] + right pad 5 + 2.0 molding
        let col_std = ct_floating_rect_dip(168.0, true);
        let expand_left_std = 168.0 - OUTER_MOLDING_DIP - 5.0 - 22.0;
        assert_eq!(col_std.left, 97.0);
        assert_eq!(col_std.right, 135.0);
        assert_eq!(col_std.top, 7.0);
        assert_eq!(col_std.bottom, 29.0);
        assert!(
            col_std.right + 4.0 <= expand_left_std,
            "Window 3 CT button must never overlap Collapsed Expand button"
        );

        // Midway collapsed (264 DIP real client width when 280 outer - 16 NC border):
        let col_mw = ct_floating_rect_dip(264.0, true);
        let expand_left_mw = 264.0 - OUTER_MOLDING_DIP - 5.0 - 22.0;
        assert_eq!(col_mw.left, 193.0);
        assert_eq!(col_mw.right, 231.0);
        assert_eq!(col_mw.top, 7.0);
        assert_eq!(col_mw.bottom, 29.0);
        assert!(col_mw.right + 4.0 <= expand_left_mw);
    }
}
