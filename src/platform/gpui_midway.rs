//! Mode 2 (Midway of Madness) GPUI view — Panorama Dark-Timber & Tarnished-Brass Stage HUD (v0.6+).
//!
//! Architecture (`DIVERGE_DESIGN.md` §3 & §4.4):
//! - Top fixed anchor area (never scrolls away): open dark-timber Hero & Live Telemetry stage
//!   (`44.0 DIP`), Riveted Bronze Archetype plaques (`30.0 DIP`), conditional tactical banner
//!   (`0.0` / `24.0 DIP`), and borderless playstyle core inscription (`18.0..32.0 DIP`).
//! - Single-scroll tactical stage (`midway-main-scroll`, ZERO nested inner scroll boxes) hosting
//!   5 homologous collapsible sections (`28.0 DIP` riveted bronze bars with live right-aligned summaries):
//!   1. Complete 6-Item Kits (default open: elastic 6-col `56.0 DIP` rows + `88x64 @2x` lossless `11:8`
//!      icons + `198.0 DIP` orthogonal recipe tree stage)
//!   2. Augment Recommendations (default collapsed: 3-group segmented tabs, skill target chips,
//!      carrier/socket badges, rarity dot when available, share/count, diamond star indicator)
//!   3. Skill Route (default collapsed: Lv 1-3 opening strip, localized full skill names, adjacent
//!      `[▲][▼]` `MoveSkillPrio` buttons, zero nanny hint copy)
//!   4. Souvenir Recommendations (default collapsed: strictly read-only `div()` ranking, zero stars)
//!   5. Other Item Pool (default collapsed: 5 category tabs + inline Panorama orthogonal craft well)
//! - High-occlusion (`>= 0.96`) 31-hero 6-column `16:9` IME picker modal (`theme.for_popover()`).
//! - Zero bare CJK strings (all localized via `crate::core::i18n`); zero Emoji; zero `g` suffix;
//!   zero `<= 9.0px` text; 100% Panorama bevel & theme primitives.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, ease_out_quint, img, linear_color_stop, linear_gradient, prelude::FluentBuilder, px, rgba,
    Animation, AnimationExt, AnyElement, App, BoxShadow, CursorStyle, ElementId, Entity,
    FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, Point,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use gpui_component::input::{Input, InputState};

use crate::core::gsi::GamePhase;
use crate::core::i18n::{
    archetype_guide, archetype_name, hero_name, item_name, tr, Language,
    UiKey,
};
use crate::core::midway::data::{ItemCategory, MidwayDb};
use crate::core::midway::recipe::{resolve_craft_tree, CraftNode, CraftTree};
use crate::core::midway::recommend::{
    build_midway_section_vms, format_clear_share, format_kit_clear_share,
    format_share_int, format_win_lift, item_matches_other_category, AugmentGroupTab,
    AugmentRarityTier, MidwaySectionId, MidwaySectionVms, MidwayViewTransientState, OtherCategory,
    RecommendedAugmentRow, RecommendedItem, RecommendedKit, RecommendedKitSlot,
};
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::{HeroDb, MidwaySectionMode};
use crate::core::ui_nav::{
    MIDWAY_ARCH_CAPSULE_H_DIP, MIDWAY_KIT_ICON_H_PX, MIDWAY_KIT_ICON_W_PX,
    MIDWAY_KIT_NAME_FONT_PX, MIDWAY_KIT_ROW_H_DIP, MIDWAY_SECTION_BAR_H_DIP,
};
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_bevel::{
    antique_corner_badge, checkmark_icon, chevron_icon, circular_augment_medallion,
    cycle_arrow_icon, diamond_emblem, double_gold_coins, fading_hairline_divider,
    focus_slot_bridge, fold_chevron_icon, orthogonal_recipe_tree_connectors,
    outer_shell_molding_overlay, panorama_bevel_control, panorama_inline_expand_row,
    panorama_scrollbar_indicator, stage_shield_icon, star_icon,
    theater_plaque_control,
    topbar_icon, wood_stage_backdrop, BevelSpec, BevelTone, ChevronDir, TopbarIcon,
};
use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, tnum_features, PanoramaTheme, CONTENT_PAD_X_DIP, FLEX_ICON_H_DIP,
    FLEX_ICON_W_DIP, FONT_DISPLAY, FONT_NUM, FONT_UI, HERO_POD_H_DIP, HERO_PORTRAIT_H_DIP,
    HERO_PORTRAIT_W_DIP, KIT_EXPANDED_H_DIP, KIT_SLOT_GAP_DIP, RECIPE_SUB_ICON_H_DIP,
    RECIPE_SUB_ICON_W_DIP,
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
    ToggleSection(MidwaySectionId),
    ToggleShowAllKits,
    ToggleShowAllAugments,
    SetItemsMode(MidwaySectionMode),
    ImportActiveKitToCustom,
    ClearCustomItems,
    SetAugmentsMode(MidwaySectionMode),
    SetSkillMode(MidwaySectionMode),
    ToggleAugmentStar(String),
    MoveSkillPrio { skill_key: String, delta: i8 },
    ResetSkillPrio,
    SelectKit(usize),
    ToggleExpandKit(usize),
    FocusKitSlot { kit_idx: usize, slot_idx: usize },
    PreviewFlexItem { kit_idx: usize, item_id: String },
    DrillRecipeItem(Option<String>),
    ToggleItemStar(String),
    ToggleExpandItem(String),
    CycleRecipeVariant(String),
    ToggleTeammateAura(String),
    SelectOtherCategory(OtherCategory),
}

pub struct MidwayViewProps<'a> {
    pub lang: Language,
    pub hero_db: &'a HeroDb,
    pub midway_db: &'a MidwayDb,
    pub session: &'a MidwaySession,
    pub assets: &'a Arc<GpuiAssetCache>,
    pub transient: &'a MidwayViewTransientState,
    pub scroll_handle: &'a ScrollHandle,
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

/// Format integer gold with thousands separator (`1,058`, `450`, zero lowercase `g` suffix).
fn format_gold_commas(gold: i32) -> String {
    let neg = gold < 0;
    let digits = gold.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + 3);
    if neg {
        out.push('-');
    }
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn rarity_meta(rarity: AugmentRarityTier, lang: Language, t: &PanoramaTheme) -> Option<(gpui::Hsla, gpui::Hsla, &'static str)> {
    match rarity {
        AugmentRarityTier::Common => Some((
            t.rarity_common,
            hex_alpha(0x5BD182, t.alphas.foreground_alpha),
            tr(lang, UiKey::MidwayRarityCommon),
        )),
        AugmentRarityTier::Uncommon => Some((
            t.rarity_uncommon,
            hex_alpha(0x63A8EE, t.alphas.foreground_alpha),
            tr(lang, UiKey::MidwayRarityUncommon),
        )),
        AugmentRarityTier::Rare => Some((
            t.rarity_rare,
            hex_alpha(0xBD85F2, t.alphas.foreground_alpha),
            tr(lang, UiKey::MidwayRarityRare),
        )),
        AugmentRarityTier::Legendary => Some((
            t.rarity_legendary,
            hex_alpha(0xF0C568, t.alphas.foreground_alpha),
            tr(lang, UiKey::MidwayRarityLegendary),
        )),
        AugmentRarityTier::Unknown => None,
    }
}

/// Low-radius antique-bronze star count badge (`★ N`, 2px radius matching Panorama segmented toggle).
fn rounded_star_pill(count: usize, t: &PanoramaTheme) -> AnyElement {
    div()
        .h(px(17.0))
        .px(px(5.5))
        .rounded(px(2.0))
        .bg(rgba_scaled(0x2B1F14D8, t.alphas.card_alpha))
        .border_1()
        .border_color(rgba_scaled(0xC8A05B88, t.alphas.border_alpha))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .flex_shrink_0()
        .child(star_icon(8.5, true, t.accent_gold_coin))
        .child(
            div()
                .font_family(FONT_NUM)
                .font_features(tnum_features())
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(t.accent_gold_coin)
                .child(SharedString::from(count.to_string())),
        )
        .into_any_element()
}

/// Compact Panorama forged-brass `Kit | Custom` (`套装 | 自选`) connected segmented toggle
/// embedded right-aligned inside each section header bar (gap: 0, shared 1px inner seam,
/// outer 2px micro-radius, native hover glow & press sink, stops click propagation so it never
/// accidentally toggles section collapse).
fn render_mode_segmented_toggle<F>(
    id_prefix: &'static str,
    mode: MidwaySectionMode,
    lang: Language,
    t: &PanoramaTheme,
    on_select: F,
) -> AnyElement
where
    F: Fn(MidwaySectionMode, &mut Window, &mut App) + Clone + 'static,
{
    let ca = t.alphas.card_alpha;
    let ba = t.alphas.border_alpha;
    let kit_active = mode.is_kit();
    let custom_active = mode.is_custom();

    let kit_active_bg = linear_gradient(
        180.0,
        linear_color_stop(rgba_scaled(0x5E4222F0, ca), 0.0),
        linear_color_stop(rgba_scaled(0x382513F4, ca), 1.0),
    );
    let custom_active_bg = linear_gradient(
        180.0,
        linear_color_stop(rgba_scaled(0x54381DF0, ca), 0.0),
        linear_color_stop(rgba_scaled(0x321F12F4, ca), 1.0),
    );
    let hover_bg = rgba_scaled(0x3A2A20C8, ca);
    let press_bg = rgba_scaled(0x160F14E6, ca);

    let on_kit = on_select.clone();
    let on_custom = on_select;

    let mut kit_btn = div()
        .id(ElementId::Name(SharedString::from(format!("{id_prefix}-kit"))))
        .h_full()
        .px(px(7.5))
        .flex()
        .items_center()
        .justify_center()
        .when(kit_active, |el| el.bg(kit_active_bg))
        .child(
            div()
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(if kit_active {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if kit_active {
                    t.accent_gold_coin
                } else {
                    t.text_ash
                })
                .whitespace_nowrap()
                .child(SharedString::from(tr(lang, UiKey::MidwayModeKit))),
        );
    if !t.click_through {
        kit_btn = kit_btn
            .cursor(CursorStyle::PointingHand)
            .when(!kit_active, |el| {
                let hbg = hover_bg;
                let pbg = press_bg;
                let tc = t.text_ivory;
                el.hover(move |s| s.bg(hbg).text_color(tc))
                    .active(move |s| s.bg(pbg).pt(px(0.5)))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                on_kit(MidwaySectionMode::Kit, w, cx);
            });
    }

    let mut custom_btn = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{id_prefix}-custom"
        ))))
        .h_full()
        .px(px(7.5))
        .flex()
        .items_center()
        .justify_center()
        .when(custom_active, |el| el.bg(custom_active_bg))
        .child(
            div()
                .font_family(FONT_UI)
                .text_size(px(10.0))
                .line_height(px(12.0))
                .font_weight(if custom_active {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if custom_active {
                    t.accent_gold_crown
                } else {
                    t.text_ash
                })
                .whitespace_nowrap()
                .child(SharedString::from(tr(lang, UiKey::MidwayModeCustom))),
        );
    if !t.click_through {
        custom_btn = custom_btn
            .cursor(CursorStyle::PointingHand)
            .when(!custom_active, |el| {
                let hbg = hover_bg;
                let pbg = press_bg;
                let tc = t.text_ivory;
                el.hover(move |s| s.bg(hbg).text_color(tc))
                    .active(move |s| s.bg(pbg).pt(px(0.5)))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                on_custom(MidwaySectionMode::Custom, w, cx);
            });
    }

    div()
        .h(px(19.0))
        .rounded(px(2.0))
        .overflow_hidden()
        .bg(rgba_scaled(0x0B0810E6, ca))
        .border_1()
        .border_color(rgba_scaled(0x7A5E3BA8, ba))
        .flex_shrink_0()
        .flex()
        .items_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(kit_btn)
        .child(
            div()
                .w(px(1.0))
                .h_full()
                .flex_shrink_0()
                .bg(rgba_scaled(0x7A5E3B90, ba)),
        )
        .child(custom_btn)
        .into_any_element()
}

/// Shared `28.0 DIP` scalloped antique-brass backstage theater section plaque (`STYLEFRAME_V2_SPEC`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_midway_section_bar<F>(
    id: &'static str,
    title: &str,
    _badge: Option<(String, bool)>,
    extra_badge: Option<AnyElement>,
    summary: Option<AnyElement>,
    mode_toggle: Option<AnyElement>,
    open: bool,
    t: &PanoramaTheme,
    on_click: F,
) -> AnyElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let left = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .child(
            div()
                .font_family(FONT_DISPLAY)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::BOLD)
                .text_color(t.text_ivory)
                .whitespace_nowrap()
                .child(SharedString::from(title.to_string())),
        );

    let mut right = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(6.0))
        .overflow_hidden();
    if let Some(sum) = summary {
        right = right.child(sum);
    }
    if let Some(ex) = extra_badge {
        right = right.child(ex);
    }
    if let Some(mt) = mode_toggle {
        right = right.child(mt);
    }
    right = right.child(fold_chevron_icon(
        10.0,
        10.0,
        open,
        if open { t.accent_gold_crown } else { t.text_ash },
    ));

    div()
        .w_full()
        .flex_shrink_0()
        .child(theater_plaque_control(
            id,
            px(MIDWAY_SECTION_BAR_H_DIP),
            open,
            true,
            false,
            t,
            div()
                .w_full()
                .px(px(18.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(left)
                .child(right)
                .into_any_element(),
            Some(on_click),
        ))
        .into_any_element()
}

// ============================================================================
// Orthogonal Recipe Tree Well (Shared by Expanded Kit Bay & Other Pool Inline)
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn render_orthogonal_recipe_well<F>(
    id_prefix: &str,
    lang: Language,
    db: &MidwayDb,
    session: &MidwaySession,
    item_id: &str,
    item_zh: &str,
    item_en: &str,
    item_cost: i32,
    item_owned: bool,
    item_starred: bool,
    craft: &CraftTree,
    drilled_from_parent: bool,
    assets: &Arc<GpuiAssetCache>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let disp_name = item_name(lang, item_id, item_zh, item_en);

    // Header left: optional `[← Back]` when drilled + item name + `[↻ Recipe i/N]` + `[Star]`
    let mut hdr_left = div()
        .flex_1()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.0))
        .min_w(px(0.0));

    if drilled_from_parent {
        let d_back = dispatch.clone();
        hdr_left = hdr_left.child(panorama_bevel_control(
            SharedString::from(format!("{id_prefix}-drill-back")),
            BevelSpec::new(px(19.0), BevelTone::DarkIron),
            t,
            div()
                .px(px(5.0))
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(chevron_icon(6.0, 8.0, ChevronDir::Left, t.accent_gold_rim))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_sand)
                        .whitespace_nowrap()
                        .child(SharedString::from(tr(lang, UiKey::MidwayRecipeBackParent))),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_back(MidwayAction::DrillRecipeItem(None), w, cx);
            }),
        ));
    }

    hdr_left = hdr_left.child(
        div()
            .font_family(FONT_UI)
            .text_size(px(12.0))
            .line_height(px(16.0))
            .font_weight(FontWeight::BOLD)
            .text_color(t.text_ivory)
            .truncate()
            .child(SharedString::from(disp_name)),
    );

    if craft.variant_count > 1 {
        let iid = item_id.to_string();
        let d_var = dispatch.clone();
        let var_txt = format!(
            "{} {}/{}",
            tr(lang, UiKey::AltRecipe),
            craft.variant_index + 1,
            craft.variant_count
        );
        hdr_left = hdr_left.child(panorama_bevel_control(
            SharedString::from(format!("{id_prefix}-alt-recipe")),
            BevelSpec::new(px(19.0), BevelTone::DarkIron),
            t,
            div()
                .px(px(5.5))
                .flex()
                .items_center()
                .gap(px(3.5))
                .child(cycle_arrow_icon(10.0, true, t.accent_gold_rim))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .font_features(tnum_features())
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_sand)
                        .whitespace_nowrap()
                        .child(SharedString::from(var_txt)),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_var(MidwayAction::CycleRecipeVariant(iid.clone()), w, cx);
            }),
        ));
    }

    // Single-item star micro-control ONLY in Custom items mode (never in Kit mode, avoiding kit/custom confusion)
    if !drilled_from_parent && session.items_mode().is_custom() {
        let iid_star = item_id.to_string();
        let d_star = dispatch.clone();
        let star_lbl = if item_starred {
            tr(lang, UiKey::MidwayStarredItemBtn)
        } else {
            tr(lang, UiKey::MidwayStarItemBtn)
        };
        hdr_left = hdr_left.child(panorama_bevel_control(
            SharedString::from(format!("{id_prefix}-star-single")),
            BevelSpec::new(
                px(19.0),
                if item_starred {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .active(item_starred),
            t,
            div()
                .px(px(5.5))
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(star_icon(
                    8.5,
                    item_starred,
                    if item_starred {
                        t.accent_gold_coin
                    } else {
                        t.text_ash
                    },
                ))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.5))
                        .line_height(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if item_starred {
                            t.accent_gold_coin
                        } else {
                            t.text_sand
                        })
                        .whitespace_nowrap()
                        .child(SharedString::from(star_lbl)),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_star(MidwayAction::ToggleItemStar(iid_star.clone()), w, cx);
            }),
        ));
    }

    // Strict 5-state Dota 2 gold readout (`DIVERGE_DESIGN.md` §3.2)
    let is_pure_antique = craft.root.children.is_empty() && craft.antique_wait_shop_roll;
    let hdr_right: AnyElement = if item_owned || craft.completed {
        div()
            .flex()
            .items_center()
            .gap(px(3.5))
            .flex_shrink_0()
            .child(checkmark_icon(10.5, t.text_emerald_bright))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_emerald_bright)
                    .child(SharedString::from(tr(lang, UiKey::MidwayOwnedTag))),
            )
            .into_any_element()
    } else if is_pure_antique {
        div()
            .font_family(FONT_UI)
            .text_size(px(10.5))
            .line_height(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.antique_purple)
            .flex_shrink_0()
            .child(SharedString::from(tr(lang, UiKey::MidwayAntiqueDropHint)))
            .into_any_element()
    } else if !session.live_match_active {
        div()
            .flex()
            .items_center()
            .gap(px(4.5))
            .flex_shrink_0()
            .child(double_gold_coins(14.0, 11.0))
            .child(
                div()
                    .font_family(FONT_NUM)
                    .font_features(tnum_features())
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.accent_gold_coin)
                    .child(SharedString::from(format_gold_commas(item_cost))),
            )
            .into_any_element()
    } else if session.gold >= craft.remaining_gold_needed {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .child(checkmark_icon(10.0, t.text_emerald_bright))
                    .child(
                        div()
                            .font_family(FONT_UI)
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_emerald_bright)
                            .child(SharedString::from(tr(lang, UiKey::MidwayGoldBuyable))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(double_gold_coins(13.5, 10.5))
                    .child(
                        div()
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent_gold_coin)
                            .child(SharedString::from(format_gold_commas(
                                craft.remaining_gold_needed,
                            ))),
                    ),
            )
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .flex_shrink_0()
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_sand)
                    .child(SharedString::from(tr(lang, UiKey::MidwayGoldRemaining))),
            )
            .child(double_gold_coins(13.5, 10.5))
            .child(
                div()
                    .font_family(FONT_NUM)
                    .font_features(tnum_features())
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_sand)
                    .child(SharedString::from(format_gold_commas(
                        craft.remaining_gold_needed,
                    ))),
            )
            .into_any_element()
    };

    let recipe_header = div()
        .w_full()
        .min_h(px(26.0))
        .px(px(8.0))
        .py(px(2.0))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(hdr_left)
        .child(hdr_right);

    let children_nodes: &[CraftNode] = &craft.root.children;
    let body: AnyElement = if children_nodes.is_empty() {
        div()
            .w_full()
            .flex_1()
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(if is_pure_antique {
                        t.antique_purple
                    } else {
                        t.text_ash
                    })
                    .child(SharedString::from(if is_pure_antique {
                        tr(lang, UiKey::MidwayAntiqueDropHint)
                    } else {
                        tr(lang, UiKey::MidwayBaseItemHint)
                    })),
            )
            .into_any_element()
    } else {
        let visible_cards = &children_nodes[..children_nodes.len().min(4)];
        let mut cards_row = div()
            .w_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0));

        for (ci, node) in visible_cards.iter().enumerate() {
            let sub_name = if node.is_recipe_scroll {
                tr(lang, UiKey::MidwayRecipeScroll).to_string()
            } else if let Some(it) = db.item(&node.item_id) {
                item_name(lang, &it.id, &it.zh, &it.en)
            } else {
                item_name(lang, &node.item_id, &node.zh, &node.item_id)
            };
            let is_owned = node.owned;
            let is_buyable =
                !is_owned && session.live_match_active && node.cost > 0 && session.gold >= node.cost;
            let can_drill = !node.owned && !node.is_recipe_scroll && !node.children.is_empty();

            let icon_box = div()
                .w(px(RECIPE_SUB_ICON_W_DIP + 2.0))
                .h(px(RECIPE_SUB_ICON_H_DIP + 2.0))
                .p(px(1.0))
                .bg(if is_owned {
                    hex_alpha(0x060E09, t.alphas.card_alpha)
                } else {
                    t.socket_frame_black
                })
                .border_1()
                .border_color(if is_owned {
                    hex_alpha(0x1E4A31, t.alphas.border_alpha)
                } else if is_buyable {
                    t.buyable_gold_side
                } else {
                    hex_alpha(0x463628, t.alphas.border_alpha)
                })
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .when_some(assets.item_icon(node.icon_id), |el, im| {
                    let mut iel = img(im)
                        .w(px(RECIPE_SUB_ICON_W_DIP))
                        .h(px(RECIPE_SUB_ICON_H_DIP))
                        .object_fit(ObjectFit::Fill);
                    if is_owned {
                        iel = iel.opacity(0.72);
                    }
                    el.child(iel)
                });

            let meta_col = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(1.5))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .font_family(FONT_UI)
                                .text_size(px(11.0))
                                .line_height(px(14.0))
                                .font_weight(if is_buyable {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if is_owned {
                                    t.text_emerald_soft
                                } else if is_buyable {
                                    t.text_ivory
                                } else {
                                    t.text_sand
                                })
                                .truncate()
                                .child(SharedString::from(sub_name)),
                        )
                        .when(can_drill, |el| {
                            el.child(chevron_icon(7.5, 7.5, ChevronDir::Down, t.accent_gold_rim))
                        }),
                )
                .child(if is_owned {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .child(
                            div()
                                .font_family(FONT_UI)
                                .text_size(px(10.5))
                                .line_height(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_emerald_bright)
                                .child(SharedString::from(tr(lang, UiKey::MidwayOwnedTag))),
                        )
                        .child(checkmark_icon(9.5, t.text_emerald_bright))
                } else {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.5))
                        .child(double_gold_coins(12.0, 9.5))
                        .child(
                            div()
                                .font_family(FONT_NUM)
                                .font_features(tnum_features())
                                .text_size(px(11.5))
                                .line_height(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_buyable {
                                    t.accent_gold_coin
                                } else {
                                    t.text_ash
                                })
                                .child(SharedString::from(format_gold_commas(node.cost))),
                        )
                });

            let card_face = div()
                .w_full()
                .px(px(6.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(icon_box)
                .child(meta_col)
                .into_any_element();

            let card_el: AnyElement = if can_drill {
                let drill_id = node.item_id.clone();
                let d_drill = dispatch.clone();
                panorama_bevel_control(
                    SharedString::from(format!("{id_prefix}-sub-{ci}")),
                    BevelSpec::new(
                        px(46.0),
                        if is_buyable {
                            BevelTone::BuyableGold
                        } else {
                            BevelTone::DarkIron
                        },
                    )
                    .flex_1(),
                    t,
                    card_face,
                    None,
                    Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                        d_drill(MidwayAction::DrillRecipeItem(Some(drill_id.clone())), w, cx);
                    }),
                )
            } else if is_owned {
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(46.0))
                    .bg(t.socket_owned_emerald())
                    .border_1()
                    .border_color(t.socket_owned_border)
                    .rounded(px(1.0))
                    .shadow(t.well_inset_shadow())
                    .flex()
                    .items_center()
                    .child(card_face)
                    .into_any_element()
            } else if is_buyable {
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(46.0))
                    .rounded(px(1.0))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .bg(t.buyable_gold_bot)
                    .child(div().w_full().h(px(1.0)).bg(t.buyable_gold_top))
                    .child(
                        div()
                            .w_full()
                            .flex_1()
                            .bg(t.card_buyable_gold())
                            .border_l_1()
                            .border_r_1()
                            .border_color(t.buyable_gold_side)
                            .flex()
                            .items_center()
                            .child(card_face),
                    )
                    .child(div().w_full().h(px(2.0)).bg(t.buyable_gold_bot))
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h(px(46.0))
                    .bg(hex_alpha(0x1A1318, t.alphas.card_alpha))
                    .border_1()
                    .border_color(hex_alpha(0x433326, t.alphas.border_alpha))
                    .rounded(px(1.0))
                    .flex()
                    .items_center()
                    .child(card_face)
                    .into_any_element()
            };
            cards_row = cards_row.child(card_el);
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(orthogonal_recipe_tree_connectors(visible_cards.len(), *t))
            .child(cards_row)
            .into_any_element()
    };

    let well_h = if children_nodes.is_empty() { 56.0 } else { 98.0 };
    div()
        .mx(px(6.0))
        .h(px(well_h))
        .bg(t.well_obsidian)
        .border_l_1()
        .border_r_1()
        .border_b_1()
        .border_color(hex_alpha(0x4E3D2A, t.alphas.border_alpha))
        .shadow(t.well_inset_shadow())
        .flex()
        .flex_col()
        .child(recipe_header)
        .child(body)
        .into_any_element()
}

// ============================================================================
// Section 1: Complete 6-Item Kits (Elastic 6-Col 56 DIP Rows + 198 DIP Expanded Bay)
// ============================================================================

fn render_kit_meta_col<F>(
    kit_idx: usize,
    kit: &RecommendedKit,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let locked = kit.selected;
    let rank_label = format!("#{}", kit_idx + 1);
    let pct_label = format_kit_clear_share(kit.kit.pick_pct, kit.kit.sample_n);
    let ca = t.alphas.card_alpha;
    let ba = t.alphas.border_alpha;

    let star_col = if locked {
        t.accent_gold_coin
    } else {
        t.accent_gold_crown
    };

    let rank_row = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.5))
        .child(star_icon(11.0, locked, star_col))
        .child(
            div()
                .font_family(FONT_NUM)
                .font_features(tnum_features())
                .text_size(px(10.5))
                .line_height(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(if locked {
                    t.accent_gold_coin
                } else {
                    t.text_ivory
                })
                .child(SharedString::from(rank_label)),
        );

    let pct_row = div().flex().items_center().justify_center().child(
        div()
            .font_family(FONT_NUM)
            .font_features(tnum_features())
            .text_size(px(9.5))
            .line_height(px(12.0))
            .font_weight(if locked {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if locked { t.text_ivory } else { t.text_sand })
            .child(SharedString::from(pct_label)),
    );

    let rest_bg = if locked {
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x523E2B, ca), 0.0),
            linear_color_stop(hex_alpha(0x2E2219, ca), 1.0),
        )
    } else {
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x261E2C, ca), 0.0),
            linear_color_stop(hex_alpha(0x16111C, ca), 1.0),
        )
    };
    let rest_border = if locked {
        hex_alpha(0xD8AE58, ba)
    } else {
        hex_alpha(0x7B603D, ba)
    };
    let hover_bg = if locked {
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x634B34, ca), 0.0),
            linear_color_stop(hex_alpha(0x3B2B20, ca), 1.0),
        )
    } else {
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x3D2E28, ca), 0.0),
            linear_color_stop(hex_alpha(0x241A1C, ca), 1.0),
        )
    };
    let hover_border = hex_alpha(0xF2C45A, ba);
    let press_bg = hex_alpha(0x150F16, ca);
    let hover_shadow = vec![BoxShadow {
        color: rgba_scaled(0xE8BC6658, ba),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(5.5),
        spread_radius: px(0.5),
        inset: false,
    }];
    let press_shadow = vec![BoxShadow {
        color: rgba_scaled(0x000000B4, ca),
        offset: Point::new(px(0.0), px(1.0)),
        blur_radius: px(2.5),
        spread_radius: px(0.0),
        inset: true,
    }];
    let locked_glow = locked.then(|| {
        vec![BoxShadow {
            color: rgba_scaled(0xE8BC6638, ba),
            offset: Point::new(px(0.0), px(0.0)),
            blur_radius: px(4.5),
            spread_radius: px(0.0),
            inset: false,
        }]
    });

    let mut cell = div()
        .id(ElementId::Name(SharedString::from(format!(
            "mw-kit-star-{kit_idx}"
        ))))
        .w(px(38.0))
        .h(px(46.0))
        .flex_shrink_0()
        .rounded(px(2.0))
        .overflow_hidden()
        .bg(rest_bg)
        .border_1()
        .border_color(rest_border)
        .when_some(locked_glow, |el, sh| el.shadow(sh))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.5))
        .child(rank_row)
        .child(pct_row);
    if t.click_through {
        cell = cell.cursor(CursorStyle::Arrow);
    } else {
        cell = cell
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| {
                s.bg(hover_bg)
                    .border_color(hover_border)
                    .shadow(hover_shadow.clone())
            })
            .active(move |s| {
                s.bg(press_bg)
                    .border_color(rest_border)
                    .shadow(press_shadow.clone())
                    .pt(px(1.0))
            })
            .on_click(move |_, w, cx| {
                dispatch(MidwayAction::SelectKit(kit_idx), w, cx);
            });
    }
    cell.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_kit_item_slot<F>(
    kit_idx: usize,
    slot_idx: usize,
    slot: &RecommendedKitSlot,
    is_focused: bool,
    lang: Language,
    assets: &Arc<GpuiAssetCache>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let is_antique = slot.category == ItemCategory::Antique;
    let slot_name = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
    let is_primary_gold = slot.is_gold_highlighted(is_focused);
    let socket_border = if slot.owned {
        hex_alpha(0x3CA362, t.alphas.border_alpha)
    } else if is_primary_gold {
        hex_alpha(0xD8AE58, t.alphas.border_alpha)
    } else {
        hex_alpha(0x413328, t.alphas.border_alpha)
    };

    let socket_glow = if slot.owned {
        Some(vec![gpui::BoxShadow {
            color: rgba_scaled(0x38B86852, t.alphas.card_alpha),
            offset: gpui::Point::new(px(0.0), px(0.0)),
            blur_radius: px(4.0),
            spread_radius: px(0.0),
            inset: false,
        }])
    } else if is_primary_gold {
        Some(vec![gpui::BoxShadow {
            color: rgba_scaled(0xE8BC6658, t.alphas.card_alpha),
            offset: gpui::Point::new(px(0.0), px(0.0)),
            blur_radius: px(4.5),
            spread_radius: px(0.0),
            inset: false,
        }])
    } else {
        None
    };

    let slot_group = SharedString::from(format!("mw-kit-{kit_idx}-slot-{slot_idx}"));
    let socket_hover_border = hex_alpha(0xF2C45A, t.alphas.border_alpha);
    let socket_hover_glow = vec![BoxShadow {
        color: rgba_scaled(0xF2C45A68, t.alphas.card_alpha),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(5.5),
        spread_radius: px(0.5),
        inset: false,
    }];

    let mut socket = div()
        .relative()
        .w(px(MIDWAY_KIT_ICON_W_PX + 2.0))
        .h(px(MIDWAY_KIT_ICON_H_PX + 2.0))
        .p(px(1.0))
        .bg(t.socket_frame_black)
        .border_1()
        .border_color(socket_border)
        .rounded(px(1.5))
        .when_some(socket_glow, |el, sh| el.shadow(sh))
        .when(!t.click_through, |el| {
            let sg = slot_group.clone();
            let sh = socket_hover_glow.clone();
            el.group_hover(sg, move |s| {
                s.border_color(socket_hover_border).shadow(sh.clone())
            })
        })
        .flex()
        .items_center()
        .justify_center()
        .when_some(assets.item_icon(slot.icon_id), |el, im| {
            el.child(
                img(im)
                    .w(px(MIDWAY_KIT_ICON_W_PX))
                    .h(px(MIDWAY_KIT_ICON_H_PX))
                    .object_fit(ObjectFit::Fill),
            )
        });

    // Subtle inner rim vignette / warm glow over socket edge (replaces crude top cyan dashes)
    if slot.owned {
        socket = socket.child(
            div()
                .absolute()
                .inset_0()
                .border_1()
                .border_color(rgba_scaled(0x52E08844, t.alphas.border_alpha)),
        );
    } else if is_primary_gold {
        socket = socket.child(
            div()
                .absolute()
                .inset_0()
                .border_1()
                .border_color(rgba_scaled(0xF5CE7A4A, t.alphas.border_alpha)),
        );
    }

    if is_antique {
        socket = socket.child(antique_corner_badge());
    }
    if slot.swapped_from_aura.is_some() {
        socket = socket.child(
            div()
                .absolute()
                .top(px(0.5))
                .left(px(0.5))
                .px(px(2.5))
                .h(px(10.0))
                .rounded(px(1.5))
                .bg(rgba(0x1C140EE8))
                .border_1()
                .border_color(t.accent_gold_rim)
                .flex()
                .items_center()
                .justify_center()
                .font_family(FONT_UI)
                .text_size(px(7.5))
                .line_height(px(8.0))
                .font_weight(FontWeight::BOLD)
                .text_color(t.accent_gold_coin)
                .child("⇄"),
        );
    }
    if slot.owned {
        socket = socket.child(
            div()
                .absolute()
                .bottom(px(0.5))
                .right(px(0.5))
                .w(px(10.0))
                .h(px(10.0))
                .bg(rgba(0x0B1E13E8))
                .border_1()
                .border_color(t.socket_owned_border)
                .flex()
                .items_center()
                .justify_center()
                .child(checkmark_icon(7.5, t.text_emerald_bright)),
        );
    }

    let d_left = dispatch.clone();
    let hover_bg = linear_gradient(
        180.0,
        linear_color_stop(rgba_scaled(0x46342C72, t.alphas.card_alpha), 0.0),
        linear_color_stop(rgba_scaled(0x281D1E52, t.alphas.card_alpha), 1.0),
    );
    let press_bg = rgba_scaled(0x160E12B8, t.alphas.card_alpha);

    let mut slot_el = div()
        .id(ElementId::Name(slot_group.clone()))
        .group(slot_group)
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(60.0))
        .py(px(2.0))
        .rounded(px(2.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_start()
        .gap(px(2.0))
        .child(socket);
    if t.click_through {
        slot_el = slot_el.cursor(CursorStyle::Arrow);
    } else {
        slot_el = slot_el
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(press_bg).pt(px(1.0)))
            .on_click(move |_, w, cx| {
                d_left(
                    MidwayAction::FocusKitSlot { kit_idx, slot_idx },
                    w,
                    cx,
                );
            });
    }
    let aura_pill: Option<AnyElement> =
        if let Some(ref aura_key) = slot.aura_group_key {
            if slot.swapped_from_aura.is_some() {
                let ak = aura_key.clone();
                let d_aura = dispatch.clone();
                let pill_label = format!("⇄ {}", tr(lang, UiKey::MidwayAuraUndoBtn));
                let mut btn = div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "mw-kit-{kit_idx}-slot-{slot_idx}-aura-undo"
                    ))))
                    .w_full()
                    .h(px(14.0))
                    .px(px(2.0))
                    .rounded(px(1.5))
                    .bg(rgba_scaled(0x221912E8, t.alphas.card_alpha))
                    .border_1()
                    .border_color(hex_alpha(0xD8AE58, t.alphas.border_alpha))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .font_family(FONT_UI)
                    .text_size(px(8.0))
                    .line_height(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.accent_gold_coin)
                    .child(SharedString::from(pill_label));
                if !t.click_through {
                    let h_bg = rgba_scaled(0x3A2B1CE8, t.alphas.card_alpha);
                    btn = btn
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(h_bg))
                        .on_click(move |_, w, cx| {
                            cx.stop_propagation();
                            d_aura(MidwayAction::ToggleTeammateAura(ak.clone()), w, cx);
                        });
                }
                Some(btn.into_any_element())
            } else if !slot.owned {
                let ak = aura_key.clone();
                let d_aura = dispatch.clone();
                let pill_label = tr(lang, UiKey::MidwayAllyAuraBtn);
                let mut btn = div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "mw-kit-{kit_idx}-slot-{slot_idx}-ally-aura"
                    ))))
                    .w_full()
                    .h(px(14.0))
                    .px(px(2.0))
                    .rounded(px(1.5))
                    .bg(rgba_scaled(0x161213D8, t.alphas.card_alpha))
                    .border_1()
                    .border_color(hex_alpha(0x5A4738, t.alphas.border_alpha))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .font_family(FONT_UI)
                    .text_size(px(8.0))
                    .line_height(px(9.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(hex_alpha(0xC6B69C, t.alphas.foreground_alpha))
                    .child(SharedString::from(pill_label));
                if !t.click_through {
                    let h_bg = rgba_scaled(0x2D221BE8, t.alphas.card_alpha);
                    let h_bd = hex_alpha(0xD8AE58, t.alphas.border_alpha);
                    let h_fg = t.accent_gold_coin;
                    btn = btn
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(h_bg).border_color(h_bd).text_color(h_fg))
                        .on_click(move |_, w, cx| {
                            cx.stop_propagation();
                            d_aura(MidwayAction::ToggleTeammateAura(ak.clone()), w, cx);
                        });
                }
                Some(btn.into_any_element())
            } else {
                None
            }
        } else {
            None
        };

    slot_el
        // Exact 9.5 DIP crisp localized item name — uniform 2-line height reserve & overflow guard
        .child(
            div()
                .w_full()
                .h(px(23.0))
                .overflow_hidden()
                .pt(px(0.5))
                .px(px(1.0))
                .flex()
                .items_start()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_h(px(22.0))
                        .overflow_hidden()
                        .text_center()
                        .font_family(FONT_UI)
                        .text_size(px(MIDWAY_KIT_NAME_FONT_PX))
                        .line_height(px(11.0))
                        .font_weight(if is_focused || is_primary_gold {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if is_focused {
                            t.accent_gold_coin
                        } else if slot.owned {
                            t.text_emerald_soft
                        } else if is_primary_gold {
                            t.accent_gold_crown
                        } else {
                            hex_alpha(0xDDD3C4, t.alphas.foreground_alpha)
                        })
                        .child(SharedString::from(slot_name)),
                ),
        )
        .when_some(aura_pill, |el, pill| el.child(pill))
        .into_any_element()
}

fn render_kit_main_strip<F>(
    kit_idx: usize,
    kit: &RecommendedKit,
    expanded: bool,
    focused_slot_idx: Option<usize>,
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let mut slots_row = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .items_start()
        .gap(px(KIT_SLOT_GAP_DIP));

    for (s_idx, slot) in kit.slots.iter().enumerate() {
        let is_focused = expanded && focused_slot_idx == Some(s_idx);
        slots_row = slots_row.child(render_kit_item_slot(
            kit_idx,
            s_idx,
            slot,
            is_focused,
            props.lang,
            props.assets,
            t,
            dispatch.clone(),
        ));
    }

    let d_exp = dispatch.clone();
    let chev_hover = rgba_scaled(0x4A362C84, t.alphas.card_alpha);
    let chev_press = rgba_scaled(0x180F14B8, t.alphas.card_alpha);
    let chev_hover_rim = rgba_scaled(0xD8AE5898, t.alphas.border_alpha);

    let mut chev_btn = div()
        .id(ElementId::Name(SharedString::from(format!(
            "mw-kit-exp-{kit_idx}"
        ))))
        .w(px(14.0))
        .h(px(46.0))
        .rounded(px(1.5))
        .border_1()
        .border_color(rgba(0x00000000))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(fold_chevron_icon(
            9.0,
            9.0,
            expanded,
            if expanded { t.accent_gold_rim } else { t.text_ash },
        ));
    if t.click_through {
        chev_btn = chev_btn.cursor(CursorStyle::Arrow);
    } else {
        chev_btn = chev_btn
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(chev_hover).border_color(chev_hover_rim))
            .active(move |s| {
                s.bg(chev_press)
                    .border_color(rgba(0x00000000))
                    .pt(px(1.0))
            })
            .on_click(move |_, w, cx| {
                d_exp(MidwayAction::ToggleExpandKit(kit_idx), w, cx);
            });
    }

    div()
        .w_full()
        .min_h(px(MIDWAY_KIT_ROW_H_DIP - 2.0))
        .py(px(2.5))
        .px(px(1.0))
        .flex()
        .items_center()
        // Left 3.0 DIP active bar column
        .child(
            div()
                .w(px(3.0))
                .h_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .when(expanded || kit.selected, |el| {
                    el.child(div().w(px(2.5)).h(px(40.0)).bg(t.accent_gold_crown))
                }),
        )
        .child(render_kit_meta_col(kit_idx, kit, t, dispatch))
        .child(div().w(px(2.0)).flex_shrink_0())
        .child(slots_row)
        // Rightmost 13.0 DIP open fold chevron column (`2px` gap + `11px` hit area)
        .child(chev_btn)
        .into_any_element()
}

fn render_kit_card<F>(
    kit_idx: usize,
    kit: &RecommendedKit,
    expanded: bool,
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    if !expanded || kit.slots.is_empty() {
        // Strict `MIDWAY_KIT_ROW_H_DIP = 56.0` borderless recessed shelf row inside parent wood well
        let row_wash = if kit.selected {
            Some(linear_gradient(
                90.0,
                linear_color_stop(rgba_scaled(0xE8BC6620, t.alphas.card_alpha), 0.0),
                linear_color_stop(rgba_scaled(0xE8BC6600, t.alphas.card_alpha), 0.55),
            ))
        } else {
            None
        };
        return div()
            .w_full()
            .min_h(px(MIDWAY_KIT_ROW_H_DIP))
            .flex()
            .items_center()
            .when_some(row_wash, |el, bg| el.bg(bg))
            .when(kit.selected, |el| {
                el.border_1()
                    .border_color(rgba_scaled(0xD8AE5878, t.alphas.border_alpha))
            })
            .child(render_kit_main_strip(
                kit_idx,
                kit,
                false,
                None,
                props,
                t,
                dispatch,
            ))
            .into_any_element();
    }

    // Expanded stage bay (`KIT_EXPANDED_H_DIP = 198.0`: 1 top + 56 + 9 + 98 + 32 + 2 bottom)
    let db = props.midway_db;
    let session = props.session;
    let lang = props.lang;
    let slot_idx = props.transient.focused_slot_idx.min(kit.slots.len() - 1);
    let focused_slot = &kit.slots[slot_idx];

    // Determine what item the recipe well is currently displaying:
    // 1) Sub-component drill-down if active
    // 2) Previewed flex item if active
    // 3) Focused kit slot
    let bag_set: std::collections::HashSet<&str> =
        session.bag.iter().map(|s| s.as_str()).collect();
    let stars = session.current_stars();

    let (well_el, active_slot_opt, well_is_compact) = if let Some(ref drill_id) = props.transient.recipe_drill_item_id {
        if let (Some(it), Some(craft)) = (
            db.item(drill_id),
            resolve_craft_tree(
                db,
                drill_id,
                &session.bag,
                session.forced_variants.get(drill_id).copied(),
            ),
        ) {
            (
                render_orthogonal_recipe_well(
                    &format!("mw-k{kit_idx}-drill"),
                    lang,
                    db,
                    session,
                    &it.id,
                    &it.zh,
                    &it.en,
                    it.cost,
                    bag_set.contains(it.id.as_str()),
                    stars.contains(&it.id),
                    &craft,
                    true,
                    props.assets,
                    t,
                    dispatch.clone(),
                ),
                Some(slot_idx),
                craft.root.children.is_empty(),
            )
        } else {
            (
                render_orthogonal_recipe_well(
                    &format!("mw-k{kit_idx}-s{slot_idx}"),
                    lang,
                    db,
                    session,
                    &focused_slot.item_id,
                    &focused_slot.zh,
                    &focused_slot.en,
                    focused_slot.cost,
                    focused_slot.owned,
                    focused_slot.starred,
                    &focused_slot.craft,
                    false,
                    props.assets,
                    t,
                    dispatch.clone(),
                ),
                Some(slot_idx),
                focused_slot.craft.root.children.is_empty(),
            )
        }
    } else if let Some(ref flex_id) = props.transient.preview_flex_item_id {
        if let (Some(it), Some(craft)) = (
            db.item(flex_id),
            resolve_craft_tree(
                db,
                flex_id,
                &session.bag,
                session.forced_variants.get(flex_id).copied(),
            ),
        ) {
            (
                render_orthogonal_recipe_well(
                    &format!("mw-k{kit_idx}-flex"),
                    lang,
                    db,
                    session,
                    &it.id,
                    &it.zh,
                    &it.en,
                    it.cost,
                    bag_set.contains(it.id.as_str()),
                    stars.contains(&it.id),
                    &craft,
                    false,
                    props.assets,
                    t,
                    dispatch.clone(),
                ),
                None,
                craft.root.children.is_empty(),
            )
        } else {
            (
                render_orthogonal_recipe_well(
                    &format!("mw-k{kit_idx}-s{slot_idx}"),
                    lang,
                    db,
                    session,
                    &focused_slot.item_id,
                    &focused_slot.zh,
                    &focused_slot.en,
                    focused_slot.cost,
                    focused_slot.owned,
                    focused_slot.starred,
                    &focused_slot.craft,
                    false,
                    props.assets,
                    t,
                    dispatch.clone(),
                ),
                Some(slot_idx),
                focused_slot.craft.root.children.is_empty(),
            )
        }
    } else {
        (
            render_orthogonal_recipe_well(
                &format!("mw-k{kit_idx}-s{slot_idx}"),
                lang,
                db,
                session,
                &focused_slot.item_id,
                &focused_slot.zh,
                &focused_slot.en,
                focused_slot.cost,
                focused_slot.owned,
                focused_slot.starred,
                &focused_slot.craft,
                false,
                props.assets,
                t,
                dispatch.clone(),
            ),
            Some(slot_idx),
            focused_slot.craft.root.children.is_empty(),
        )
    };

    // Flexible replacements strip (wraps cleanly so long localized names never clip on the right)
    let mut flex_capsules = div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(5.0));

    for (f_idx, fl) in kit
        .flex_items
        .iter()
        .filter(|fl| !kit.slots.iter().any(|s| s.item_id == fl.item_id))
        .take(4)
        .enumerate()
    {
        let fid_l = fl.item_id.clone();
        let d_l = dispatch.clone();
        let fname = item_name(lang, &fl.item_id, &fl.zh, &fl.en);
        let is_preview = props.transient.preview_flex_item_id.as_deref() == Some(fl.item_id.as_str());

        let cap = div()
            .child(panorama_bevel_control(
                SharedString::from(format!("mw-k{kit_idx}-fl-{f_idx}")),
                BevelSpec::new(
                    px(24.0),
                    if is_preview {
                        BevelTone::RivetedBronzeActive
                    } else {
                        BevelTone::DarkIron
                    },
                )
                .active(is_preview),
                t,
                div()
                    .pl(px(3.0))
                    .pr(px(7.0))
                    .flex()
                    .items_center()
                    .gap(px(4.5))
                    .child(
                        div()
                            .w(px(FLEX_ICON_W_DIP + 2.0))
                            .h(px(FLEX_ICON_H_DIP + 2.0))
                            .p(px(1.0))
                            .bg(t.socket_frame_black)
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .when_some(props.assets.item_icon(fl.icon_id), |el, im| {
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
                            .font_family(FONT_UI)
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if fl.starred || is_preview {
                                t.accent_gold_coin
                            } else {
                                t.text_ivory
                            })
                            .whitespace_nowrap()
                            .child(SharedString::from(fname)),
                    )
                    .into_any_element(),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_l(
                        MidwayAction::PreviewFlexItem {
                            kit_idx,
                            item_id: fid_l.clone(),
                        },
                        w,
                        cx,
                    );
                }),
            ));
        flex_capsules = flex_capsules.child(cap);
    }

    let flex_bar = div()
        .w_full()
        .min_h(px(32.0))
        .px(px(8.0))
        .py(px(4.5))
        .flex()
        .items_start()
        .gap(px(6.0))
        .child(
            div()
                .pt(px(4.0))
                .font_family(FONT_UI)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_ash)
                .flex_shrink_0()
                .child(SharedString::from(tr(lang, UiKey::FlexDrawerLabel))),
        )
        .child(flex_capsules);

    let bay_h = if well_is_compact {
        KIT_EXPANDED_H_DIP - 42.0
    } else {
        KIT_EXPANDED_H_DIP
    };
    div()
        .w_full()
        .min_h(px(bay_h))
        .rounded(px(1.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .bg(rgba_scaled(0x0B0810CC, t.alphas.card_alpha))
        .child(
            div()
                .w_full()
                .h(px(1.0))
                .bg(hex_alpha(0x826643, t.alphas.border_alpha)),
        )
        .child(
            div()
                .w_full()
                .min_h(px(bay_h - 3.0))
                .bg(t.kit_expanded_bay())
                .border_l_1()
                .border_r_1()
                .border_color(rgba_scaled(0x634E3678, t.alphas.border_alpha))
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .min_h(px(MIDWAY_KIT_ROW_H_DIP))
                        .flex()
                        .items_center()
                        .child(render_kit_main_strip(
                            kit_idx,
                            kit,
                            true,
                            active_slot_opt,
                            props,
                            t,
                            dispatch.clone(),
                        )),
                )
                .child(focus_slot_bridge(slot_idx, *t))
                .when_some(
                    focused_slot
                        .swapped_from_aura
                        .as_ref()
                        .zip(focused_slot.aura_group_key.as_ref()),
                    |el, ((orig_id, orig_zh, orig_en), aura_key)| {
                        let orig_name = item_name(lang, orig_id, orig_zh, orig_en);
                        let banner_txt = format!(
                            "{} ({}: {})",
                            tr(lang, UiKey::MidwayAuraSwappedPrefix),
                            tr(lang, UiKey::MidwayAuraSwappedOrig),
                            orig_name
                        );
                        let ak = aura_key.clone();
                        let d_undo = dispatch.clone();
                        let mut undo_btn = div()
                            .id(ElementId::Name(SharedString::from(format!(
                                "mw-kit-{kit_idx}-banner-undo-{slot_idx}"
                            ))))
                            .px(px(6.0))
                            .h(px(16.0))
                            .rounded(px(1.5))
                            .bg(rgba_scaled(0x281E14E8, t.alphas.card_alpha))
                            .border_1()
                            .border_color(t.accent_gold_rim)
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family(FONT_UI)
                            .text_size(px(9.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent_gold_coin)
                            .child(SharedString::from(tr(lang, UiKey::MidwayAuraUndoBtn)));
                        if !t.click_through {
                            let h_bg = rgba_scaled(0x3D2E1CE8, t.alphas.card_alpha);
                            undo_btn = undo_btn
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(h_bg))
                                .on_click(move |_, w, cx| {
                                    d_undo(MidwayAction::ToggleTeammateAura(ak.clone()), w, cx);
                                });
                        }
                        el.child(
                            div()
                                .w_full()
                                .px(px(8.0))
                                .py(px(3.0))
                                .bg(rgba_scaled(0x1D1610D8, t.alphas.card_alpha))
                                .border_b_1()
                                .border_color(rgba_scaled(0x523E2988, t.alphas.border_alpha))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .font_family(FONT_UI)
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.accent_gold_crown)
                                        .child(SharedString::from(banner_txt)),
                                )
                                .child(undo_btn),
                        )
                    },
                )
                .child(well_el)
                .child(flex_bar),
        )
        .child(
            div()
                .w_full()
                .h(px(2.0))
                .bg(rgba_scaled(0x08060DE0, t.alphas.border_alpha)),
        )
        .with_animation(
            SharedString::from(format!("mw-kit-bay-open-{kit_idx}")),
            Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(0.35 + 0.65 * delta),
        )
        .into_any_element()
}

fn render_section_kits<F>(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let session = props.session;
    let open = props.transient.kits_open;
    let show_all = props.transient.show_all_kits;
    let items_mode = session.items_mode();
    let d_toggle = dispatch.clone();
    let d_mode = dispatch.clone();

    let summary_el = (!open).then(|| {
        let (items, overflow): (Vec<(u16, bool)>, usize) = if items_mode.is_custom() {
            let starred: Vec<_> = session
                .board
                .all_optional_items()
                .into_iter()
                .filter(|it| it.starred)
                .collect();
            let total = starred.len();
            let picked = starred
                .into_iter()
                .take(5)
                .map(|it| (it.icon_id, it.craft.completed || it.craft.root.owned))
                .collect();
            (picked, total.saturating_sub(5))
        } else if let Some(active) = session
            .board
            .active_kit()
            .or_else(|| session.board.kits.first())
        {
            let picked = active
                .slots
                .iter()
                .take(6)
                .map(|s| (s.icon_id, s.owned))
                .collect();
            (picked, 0)
        } else {
            (Vec::new(), 0)
        };

        if items.is_empty() {
            return None;
        }

        let mut strip = div()
            .flex()
            .items_center()
            .gap(px(2.5))
            .flex_shrink_0();
        for (icon_id, owned) in items {
            let border_col = if owned {
                hex_alpha(0x3CA362, t.alphas.border_alpha)
            } else {
                t.accent_brass_line
            };
            let mut slot_el = div()
                .w(px(22.0))
                .h(px(16.5))
                .rounded(px(2.0))
                .overflow_hidden()
                .flex_shrink_0()
                .bg(t.socket_frame_black)
                .border_1()
                .border_color(border_col)
                .flex()
                .items_center()
                .justify_center();
            if let Some(im) = props.assets.item_icon(icon_id) {
                slot_el = slot_el.child(
                    img(im)
                        .w(px(20.0))
                        .h(px(14.5))
                        .rounded(px(2.0))
                        .object_fit(ObjectFit::Fill),
                );
            }
            strip = strip.child(slot_el);
        }
        if overflow > 0 {
            strip = strip.child(
                div()
                    .font_family(FONT_NUM)
                    .font_features(tnum_features())
                    .text_size(px(10.0))
                    .line_height(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_sand)
                    .flex_shrink_0()
                    .child(SharedString::from(format!("+{overflow}"))),
            );
        }
        Some(strip.into_any_element())
    })
    .flatten();

    let star_pill = (items_mode.is_custom() && session.starred_count() > 0)
        .then(|| rounded_star_pill(session.starred_count(), t));
    let mode_toggle = Some(render_mode_segmented_toggle(
        "mw-items-mode",
        items_mode,
        lang,
        t,
        move |m, w, cx| d_mode(MidwayAction::SetItemsMode(m), w, cx),
    ));
    let header_bar = render_midway_section_bar(
        "mw-sec-kits",
        tr(lang, UiKey::KitsSectionTitle),
        None,
        star_pill,
        summary_el,
        mode_toggle,
        open,
        t,
        move |_, w, cx| d_toggle(MidwayAction::ToggleSection(MidwaySectionId::Kits), w, cx),
    );

    if !open {
        return header_bar;
    }

    let mut sec = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(header_bar);

    // Borderless recessed dark wood shelf well (#0D0A10, 1px inset top shadow + 1px bottom catchlight)
    let mut shelf_well = div()
        .w_full()
        .bg(t.well_obsidian)
        .shadow(t.well_inset_shadow())
        .border_t_1()
        .border_color(rgba_scaled(0x040207E8, t.alphas.border_alpha))
        .flex()
        .flex_col();

    if items_mode.is_custom() {
        // Custom Equipment Mode: compact toolbar (`Import Kit` / `Clear`) + selected target strip
        // with green owned-checkmarks + full 5-category hero item pool.
        let all_items = session.board.all_optional_items();
        let selected_items: Vec<&RecommendedItem> =
            all_items.iter().copied().filter(|it| it.starred).collect();

        let mut custom_hdr = div()
            .w_full()
            .px(px(8.0))
            .pt(px(6.0))
            .pb(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0));

        let left_status = if selected_items.is_empty() {
            div()
                .min_w(px(0.0))
                .flex_1()
                .font_family(FONT_UI)
                .text_size(px(10.5))
                .line_height(px(14.0))
                .text_color(t.text_ash)
                .truncate()
                .child(SharedString::from(tr(
                    lang,
                    UiKey::MidwayCustomItemsEmptyHint,
                )))
        } else {
            div()
                .min_w(px(0.0))
                .flex_1()
                .font_family(FONT_UI)
                .font_features(tnum_features())
                .text_size(px(10.5))
                .line_height(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.accent_gold_coin)
                .truncate()
                .child(SharedString::from(format!(
                    "{} {}",
                    tr(lang, UiKey::MidwayCustomSelectedCount),
                    selected_items.len()
                )))
        };
        custom_hdr = custom_hdr.child(left_status);

        let mut actions_row = div().flex().items_center().gap(px(5.0)).flex_shrink_0();
        if !session.board.kits.is_empty() {
            let d_import = dispatch.clone();
            actions_row = actions_row.child(panorama_bevel_control(
                SharedString::from("mw-custom-import-kit"),
                BevelSpec::new(px(20.0), BevelTone::DarkIron).disabled(t.click_through),
                t,
                div()
                    .px(px(6.5))
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_sand)
                    .whitespace_nowrap()
                    .child(SharedString::from(tr(lang, UiKey::MidwayImportKit)))
                    .into_any_element(),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_import(MidwayAction::ImportActiveKitToCustom, w, cx);
                }),
            ));
        }
        if !selected_items.is_empty() {
            let d_clear = dispatch.clone();
            actions_row = actions_row.child(panorama_bevel_control(
                SharedString::from("mw-custom-clear-items"),
                BevelSpec::new(px(20.0), BevelTone::DarkIron).disabled(t.click_through),
                t,
                div()
                    .px(px(6.5))
                    .font_family(FONT_UI)
                    .text_size(px(10.0))
                    .line_height(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_ash)
                    .whitespace_nowrap()
                    .child(SharedString::from(tr(lang, UiKey::MidwayClearCustom)))
                    .into_any_element(),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_clear(MidwayAction::ClearCustomItems, w, cx);
                }),
            ));
        }
        custom_hdr = custom_hdr.child(actions_row);
        shelf_well = shelf_well.child(custom_hdr);

        if !selected_items.is_empty() {
            let mut chips = div()
                .w_full()
                .px(px(8.0))
                .pb(px(6.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(5.0));
            for (ci, it) in selected_items.iter().enumerate() {
                let iid = it.item_id.clone();
                let d_unpin = dispatch.clone();
                let owned = it.craft.completed || it.craft.root.owned;
                let mut chip = div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "mw-custom-item-chip-{ci}"
                    ))))
                    .h(px(24.0))
                    .px(px(5.0))
                    .rounded(px(2.0))
                    .bg(if owned {
                        rgba_scaled(0x162920D8, t.alphas.card_alpha)
                    } else {
                        rgba_scaled(0x2B1F14D8, t.alphas.card_alpha)
                    })
                    .border_1()
                    .border_color(if owned {
                        rgba_scaled(0x3DB67A98, t.alphas.border_alpha)
                    } else {
                        rgba_scaled(0xC8A05B98, t.alphas.border_alpha)
                    })
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .when_some(props.assets.item_icon(it.icon_id), |el, im| {
                        el.child(
                            img(im)
                                .w(px(22.0))
                                .h(px(16.0))
                                .object_fit(ObjectFit::Fill),
                        )
                    })
                    .child(
                        div()
                            .font_family(FONT_UI)
                            .text_size(px(10.5))
                            .line_height(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if owned {
                                t.text_emerald_bright
                            } else {
                                t.text_ivory
                            })
                            .whitespace_nowrap()
                            .child(SharedString::from(item_name(
                                lang,
                                &it.item_id,
                                &it.zh,
                                props
                                    .midway_db
                                    .item(&it.item_id)
                                    .map(|d| d.en.as_str())
                                    .unwrap_or(&it.item_id),
                            ))),
                    )
                    .when(owned, |el| {
                        el.child(checkmark_icon(9.5, t.text_emerald_bright))
                    });
                if !t.click_through {
                    let hbg = rgba_scaled(0x4A2622D8, t.alphas.card_alpha);
                    chip = chip
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.bg(hbg))
                        .on_click(move |_, w, cx| {
                            d_unpin(MidwayAction::ToggleItemStar(iid.clone()), w, cx);
                        });
                }
                chips = chips.child(chip);
            }
            shelf_well = shelf_well.child(chips);
        }

        if !all_items.is_empty() {
            shelf_well = shelf_well.child(render_inline_other_pool_body(
                all_items, props, t, dispatch,
            ));
        }
    } else {
        // Kit Equipment Mode (default): best 6-item kit + inline expand for alternative kits
        let total_kits = session.board.kits.len();
        if session.board.kits.is_empty() {
            shelf_well = shelf_well.child(
                div()
                    .w_full()
                    .p(px(10.0))
                    .font_family(FONT_UI)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(t.text_ash)
                    .child(SharedString::from(tr(lang, UiKey::MidwayNoKitsHint))),
            );
        } else {
            let show_limit = if show_all {
                total_kits
            } else if let Some(exp_idx) = session.expanded_kit_idx {
                (exp_idx + 1).min(total_kits)
            } else {
                1usize
            };

            for (k_idx, kit) in session.board.kits.iter().take(show_limit).enumerate() {
                if k_idx > 0 {
                    shelf_well = shelf_well.child(fading_hairline_divider(*t));
                }
                let is_exp = session.expanded_kit_idx == Some(k_idx);
                shelf_well = shelf_well.child(render_kit_card(
                    k_idx,
                    kit,
                    is_exp,
                    props,
                    t,
                    dispatch.clone(),
                ));
            }
        }

        if let Some(dyn_panel) =
            crate::platform::gpui_flex_endgame::render_dynamic_flex_slots_panel(props, t)
        {
            shelf_well = shelf_well.child(dyn_panel);
        }
        if let Some(endgame_panel) =
            crate::platform::gpui_flex_endgame::render_endgame_six_slotted_panel(props, t)
        {
            shelf_well = shelf_well.child(endgame_panel);
        }

        if total_kits > 1 {
            let d_all = dispatch;
            let kits_label = format!("{} ({total_kits})", tr(lang, UiKey::MidwayMoreBuilds));
            shelf_well = shelf_well
                .child(fading_hairline_divider(*t))
                .child(panorama_inline_expand_row(
                    "mw-kits-expand-all",
                    kits_label,
                    show_all,
                    t,
                    move |_, w, cx| d_all(MidwayAction::ToggleShowAllKits, w, cx),
                ));
        }
    }

    shelf_well = shelf_well.child(
        div()
            .w_full()
            .h(px(1.0))
            .bg(rgba_scaled(0x523F2B48, t.alphas.border_alpha)),
    );
    sec = sec.child(shelf_well);

    sec.into_any_element()
}

// ============================================================================
// Section 2: Augment Recommendations (Unified Real-Icon Circular Medallion List)
// ============================================================================

fn render_augment_row<F>(
    idx: usize,
    row: &RecommendedAugmentRow,
    custom_mode: bool,
    lang: Language,
    assets: &Arc<GpuiAssetCache>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let aid = row.affix_id.clone();
    let is_selected = custom_mode && row.starred;

    let (rarity_bar_col, rarity_text_col, rarity_label) = rarity_meta(row.rarity, lang, t)
        .unwrap_or((t.accent_brass_line, t.text_ash, ""));

    // Subtle left-to-right ambient rarity glow mist (echoing real game shop card tinting)
    let mut mist_start = rarity_bar_col;
    mist_start.a = if is_selected {
        0.22 * t.alphas.card_alpha
    } else {
        0.13 * t.alphas.card_alpha
    };
    let mut mist_end = rarity_bar_col;
    mist_end.a = 0.0;

    let icon_img = row.icon_id.and_then(|id| assets.aug_icon(id));
    let medallion = circular_augment_medallion(icon_img, rarity_bar_col, 26.0, *t);

    let is_souvenir_affix = row.affix_id.contains("_relic_");
    let full_title = if !row.carrier_badge.is_empty()
        && row.group != AugmentGroupTab::NeutralPool
        && !row.display_name.starts_with(&row.carrier_badge)
    {
        format!("{} · {}", row.carrier_badge, row.display_name)
    } else {
        row.display_name.clone()
    };

    let sub_cue = if is_souvenir_affix && !row.carrier_badge.is_empty() {
        row.carrier_badge.clone()
    } else {
        String::new()
    };

    let lift_val = row.win_lift_pp;
    let lift_str = lift_val
        .map(format_win_lift)
        .unwrap_or_else(|| "--".to_string());
    let lift_col = if is_selected {
        t.accent_gold_coin
    } else if lift_val.is_some_and(|v| v >= 0.05) {
        t.text_emerald_bright
    } else if lift_val.is_some_and(|v| v <= -0.05) {
        t.text_dire_red
    } else {
        t.text_sand
    };
    let aug_group = SharedString::from(format!("mw-aug-row-{idx}"));
    let hover_bg = linear_gradient(
        90.0,
        linear_color_stop(rgba_scaled(0x4C372B78, t.alphas.card_alpha), 0.0),
        linear_color_stop(rgba_scaled(0x2D202458, t.alphas.card_alpha), 1.0),
    );
    let press_bg = rgba_scaled(0x160E12BC, t.alphas.card_alpha);
    let star_hover_ring = rgba_scaled(0xE8BC66A8, t.alphas.border_alpha);
    let star_hover_bg = rgba_scaled(0x3B2B1E96, t.alphas.card_alpha);

    let mut aug_row = div()
        .id(ElementId::Name(aug_group.clone()))
        .group(aug_group.clone())
        .relative()
        .w_full()
        .h(px(34.0))
        .flex_shrink_0()
        .bg(linear_gradient(
            90.0,
            linear_color_stop(mist_start, 0.0),
            linear_color_stop(mist_end, 0.44),
        ))
        .flex()
        .items_center()
        .gap(px(8.0))
        .pr(px(10.0));
    if !custom_mode || t.click_through {
        aug_row = aug_row.cursor(CursorStyle::Arrow);
    } else {
        aug_row = aug_row
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(press_bg).pt(px(1.0)))
            .on_click(move |_, w, cx| {
                dispatch(MidwayAction::ToggleAugmentStar(aid.clone()), w, cx);
            });
    }

    aug_row
        .child(
            div()
                .w(px(3.0))
                .h(px(27.0))
                .rounded_r(px(1.5))
                .bg(rarity_bar_col)
                .flex_shrink_0(),
        )
        .child(medallion)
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
                        .w_full()
                        .font_family(FONT_UI)
                        .text_size(px(11.5))
                        .line_height(px(14.5))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if !row.is_recommended && !is_selected {
                            t.text_ash
                        } else {
                            t.text_ivory
                        })
                        .truncate()
                        .child(SharedString::from(full_title)),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .when(!rarity_label.is_empty(), |el| {
                            let mut pill_bg = rarity_bar_col;
                            pill_bg.a = 0.24 * t.alphas.card_alpha;
                            el.child(
                                div()
                                    .px(px(4.0))
                                    .h(px(12.5))
                                    .rounded(px(1.5))
                                    .bg(pill_bg)
                                    .flex()
                                    .items_center()
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .font_family(FONT_UI)
                                            .text_size(px(9.0))
                                            .line_height(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rarity_text_col)
                                            .child(SharedString::from(rarity_label)),
                                    ),
                            )
                        })
                        .when(!sub_cue.is_empty(), |el| {
                            el.child(
                                div()
                                    .font_family(FONT_UI)
                                    .text_size(px(9.5))
                                    .line_height(px(12.0))
                                    .text_color(t.text_ash)
                                    .truncate()
                                    .child(SharedString::from(sub_cue)),
                            )
                        }),
                ),
        )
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
                        .text_size(px(11.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(lift_col)
                        .child(SharedString::from(lift_str)),
                ),
        )
        .when(custom_mode, |el| {
            el.child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded(px(2.0))
                    .border_1()
                    .border_color(if is_selected {
                        rgba_scaled(0xC8A05B88, t.alphas.border_alpha)
                    } else {
                        rgba_scaled(0x4E3D2A66, t.alphas.border_alpha)
                    })
                    .when(!t.click_through, |el| {
                        el.group_hover(aug_group, move |s| {
                            s.bg(star_hover_bg).border_color(star_hover_ring)
                        })
                    })
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(star_icon(
                        10.5,
                        is_selected,
                        if is_selected {
                            t.accent_gold_coin
                        } else {
                            t.text_sand
                        },
                    )),
            )
        })
        .into_any_element()
}

fn render_section_augments<F>(
    props: &MidwayViewProps<'_>,
    vms: &MidwaySectionVms,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let aug_mode = props.session.augments_mode();
    let custom_mode = aug_mode.is_custom();
    let star_cnt = vms.augments.iter().filter(|r| r.starred).count();
    let open = props.transient.augments_open;
    let show_all = props.transient.show_all_augments;

    // In Kit mode, showcase the archetype's best recommended augment set (CoreSkill + positive synergy
    // + owned/bound special souvenir augments). In Custom mode, expose 100% of legal augments for free selection.
    let visible_rows: Vec<&RecommendedAugmentRow> = if custom_mode {
        vms.augments.iter().collect()
    } else {
        let recs: Vec<&RecommendedAugmentRow> =
            vms.augments.iter().filter(|r| r.is_recommended).collect();
        if recs.is_empty() {
            vms.augments.iter().take(6).collect()
        } else {
            recs
        }
    };
    let total_cnt = visible_rows.len();

    let summary_el = (!open)
        .then(|| {
            let (icons, overflow) = if custom_mode {
                if star_cnt == 0 {
                    (Vec::new(), 0)
                } else {
                    let picked = vms
                        .augments
                        .iter()
                        .filter(|r| r.starred)
                        .take(5)
                        .map(|r| {
                            let rim = rarity_meta(r.rarity, lang, t)
                                .map(|(bar, _, _)| bar)
                                .unwrap_or(t.accent_brass_line);
                            (r.icon_id, rim)
                        })
                        .collect();
                    (picked, star_cnt.saturating_sub(5))
                }
            } else {
                let mut seen_icons = Vec::with_capacity(6);
                let mut picked = Vec::with_capacity(6);
                for r in &visible_rows {
                    if picked.len() >= 6 {
                        break;
                    }
                    if let Some(id) = r.icon_id {
                        if seen_icons.contains(&id) {
                            continue;
                        }
                        seen_icons.push(id);
                    }
                    let rim = rarity_meta(r.rarity, lang, t)
                        .map(|(bar, _, _)| bar)
                        .unwrap_or(t.accent_brass_line);
                    picked.push((r.icon_id, rim));
                }
                (picked, 0)
            };

            if icons.is_empty() {
                return None;
            }

            let mut strip = div()
                .flex()
                .items_center()
                .gap(px(3.5))
                .flex_shrink_0();
            for (icon_opt, rim) in icons {
                let mut circle = div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded_full()
                    .overflow_hidden()
                    .flex_shrink_0()
                    .bg(rgba_scaled(0x140E14EC, t.alphas.card_alpha))
                    .border_1()
                    .border_color(rim)
                    .flex()
                    .items_center()
                    .justify_center();
                if let Some(icon_img) = icon_opt.and_then(|id| props.assets.aug_icon(id)) {
                    circle = circle.child(
                        img(icon_img)
                            .w_full()
                            .h_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    );
                } else {
                    circle = circle.child(diamond_emblem(8.0, rim));
                }
                strip = strip.child(circle);
            }
            if overflow > 0 {
                strip = strip.child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(10.0))
                        .line_height(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_sand)
                        .flex_shrink_0()
                        .child(SharedString::from(format!("+{overflow}"))),
                );
            }
            Some(strip.into_any_element())
        })
        .flatten();

    let star_pill = (custom_mode && star_cnt > 0).then(|| rounded_star_pill(star_cnt, t));
    let d_toggle = dispatch.clone();
    let d_mode = dispatch.clone();
    let mode_toggle = Some(render_mode_segmented_toggle(
        "mw-augs-mode",
        aug_mode,
        lang,
        t,
        move |m, w, cx| d_mode(MidwayAction::SetAugmentsMode(m), w, cx),
    ));
    let header_bar = render_midway_section_bar(
        "mw-sec-augments",
        tr(lang, UiKey::MidwaySecAugments),
        None,
        star_pill,
        summary_el,
        mode_toggle,
        open,
        t,
        move |_, w, cx| d_toggle(MidwayAction::ToggleSection(MidwaySectionId::Augments), w, cx),
    );

    if !open {
        return header_bar;
    }

    let default_limit = if custom_mode {
        5usize
    } else if props.transient.kits_open && props.session.expanded_kit_idx.is_none() {
        4usize
    } else {
        6usize
    };
    let aug_limit = if show_all {
        total_cnt
    } else {
        default_limit.min(total_cnt)
    };
    let mut well = div()
        .w_full()
        .bg(t.well_obsidian)
        .shadow(t.well_inset_shadow())
        .border_t_1()
        .border_color(rgba_scaled(0x040207E8, t.alphas.border_alpha))
        .flex()
        .flex_col();

    if custom_mode && star_cnt == 0 {
        well = well
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .text_color(t.text_ash)
                    .child(SharedString::from(tr(
                        lang,
                        UiKey::MidwayCustomAugsEmptyHint,
                    ))),
            )
            .child(fading_hairline_divider(*t));
    }

    for (ri, row) in visible_rows.iter().take(aug_limit).enumerate() {
        if ri > 0 {
            well = well.child(fading_hairline_divider(*t));
        }
        well = well.child(render_augment_row(
            ri,
            row,
            custom_mode,
            lang,
            props.assets,
            t,
            dispatch.clone(),
        ));
    }

    if total_cnt > default_limit || show_all {
        let d_all = dispatch;
        let hidden_cnt = total_cnt.saturating_sub(aug_limit);
        let expand_label = if show_all {
            tr(lang, UiKey::MidwayCollapseList).to_string()
        } else if custom_mode {
            format!(
                "{} (+{hidden_cnt})",
                tr(lang, UiKey::MidwayExpandAllAugments)
            )
        } else {
            format!(
                "{} (+{hidden_cnt})",
                tr(lang, UiKey::MidwayExpandMoreRecAugments)
            )
        };
        well = well
            .child(fading_hairline_divider(*t))
            .child(panorama_inline_expand_row(
                "mw-aug-expand-all",
                expand_label,
                show_all,
                t,
                move |_, w, cx| d_all(MidwayAction::ToggleShowAllAugments, w, cx),
            ));
    }

    well = well.child(
        div()
            .w_full()
            .h(px(1.0))
            .bg(rgba_scaled(0x523F2B48, t.alphas.border_alpha)),
    );

    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(header_bar)
        .child(well.with_animation(
            "mw-sec-aug-well",
            Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(0.35 + 0.65 * delta),
        ))
        .into_any_element()
}

// ============================================================================
// Section 3: Skill Route (Kit = Baked Lv 1-10 Order | Custom = Manual Q/W/E/R Priority)
// ============================================================================

fn render_section_skill_route<F>(
    props: &MidwayViewProps<'_>,
    vms: &MidwaySectionVms,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let open = props.transient.skill_route_open;
    let skill_mode = props.session.skill_mode();
    let custom_mode = skill_mode.is_custom();

    // Right-aligned collapsed sequence summary: 4 circular official skill icons (`18×18 DIP`)
    let mut seq_summary = div().flex().items_center().gap(px(3.5));
    for (si, step) in vms.skill_steps.iter().enumerate() {
        if si > 0 {
            seq_summary = seq_summary.child(chevron_icon(
                5.5,
                8.0,
                ChevronDir::Right,
                t.accent_brass_line,
            ));
        }
        if let Some(icon_img) = step.icon_id.and_then(|id| props.assets.aug_icon(id)) {
            let rim = if step.is_ultimate {
                t.accent_gold_coin
            } else {
                t.accent_brass_line
            };
            seq_summary = seq_summary.child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .rounded_full()
                    .overflow_hidden()
                    .flex_shrink_0()
                    .bg(rgba_scaled(0x140E14EC, t.alphas.card_alpha))
                    .border_1()
                    .border_color(rim)
                    .child(
                        img(icon_img)
                            .w_full()
                            .h_full()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover),
                    ),
            );
        } else {
            seq_summary = seq_summary.child(
                div()
                    .max_w(px(56.0))
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if step.is_ultimate {
                        t.accent_gold_coin
                    } else {
                        t.text_ivory
                    })
                    .truncate()
                    .child(SharedString::from(step.display_name.clone())),
            );
        }
    }

    let d_toggle = dispatch.clone();
    let d_mode = dispatch.clone();
    let mode_toggle = Some(render_mode_segmented_toggle(
        "mw-skill-mode",
        skill_mode,
        lang,
        t,
        move |m, w, cx| d_mode(MidwayAction::SetSkillMode(m), w, cx),
    ));
    let header_bar = render_midway_section_bar(
        "mw-sec-skills",
        tr(lang, UiKey::MidwaySecSkillRoute),
        None,
        None,
        (!open).then(|| seq_summary.into_any_element()),
        mode_toggle,
        open,
        t,
        move |_, w, cx| {
            d_toggle(
                MidwayAction::ToggleSection(MidwaySectionId::SkillRoute),
                w,
                cx,
            )
        },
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
        .flex()
        .flex_col();

    if !custom_mode && !vms.baked_skill_order_10.is_empty() {
        // Kit mode: crisp 1..10 level visual icon sequence straight from the archetype's baked `skill_order`
        let mut lv_strip = div()
            .w_full()
            .px(px(8.0))
            .py(px(7.0))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_sand)
                    .child(SharedString::from(tr(
                        lang,
                        UiKey::MidwaySkillBaked10Prefix,
                    ))),
            );
        let mut grid_row = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(3.0));
        for (lvl_idx, (icon_opt, name, is_ult)) in vms.baked_skill_order_10.iter().enumerate() {
            let rim = if *is_ult {
                t.accent_gold_coin
            } else {
                t.accent_brass_line
            };
            let icon_img = icon_opt.and_then(|id| props.assets.aug_icon(id));
            let cell = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.5))
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(9.5))
                        .line_height(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if *is_ult {
                            t.accent_gold_coin
                        } else {
                            t.text_ash
                        })
                        .child(SharedString::from(format!("{}", lvl_idx + 1))),
                )
                .child(if let Some(im) = icon_img {
                    circular_augment_medallion(Some(im), rim, 24.0, *t)
                } else {
                    div()
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded_full()
                        .bg(rgba_scaled(0x140E14EC, t.alphas.card_alpha))
                        .border_1()
                        .border_color(rim)
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(FONT_UI)
                        .text_size(px(9.5))
                        .text_color(t.text_ivory)
                        .child(SharedString::from(
                            name.chars().take(1).collect::<String>(),
                        ))
                        .into_any_element()
                });
            grid_row = grid_row.child(cell);
        }
        lv_strip = lv_strip.child(grid_row);
        well = well.child(lv_strip);
    } else {
        // Custom mode (or fallback when baked 10-level order absent): Lv 1-3 opening strip + reset button
        let mut open3_flow = div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(4.5))
            .gap_y(px(4.0))
            .child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_sand)
                    .flex_shrink_0()
                    .child(SharedString::from(tr(
                        lang,
                        UiKey::MidwaySkillFirst3Prefix,
                    ))),
            );
        for (lvl_idx, (icon_opt, name)) in vms.opening_three_levels.iter().enumerate() {
            if lvl_idx > 0 {
                open3_flow = open3_flow.child(chevron_icon(
                    5.0,
                    7.5,
                    ChevronDir::Right,
                    t.accent_brass_line,
                ));
            }
            let icon_img = icon_opt.and_then(|id| props.assets.aug_icon(id));
            let mut step_chip = div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .flex_shrink_0()
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(10.5))
                        .line_height(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_sand)
                        .child(SharedString::from(format!("{}:", lvl_idx + 1))),
                );
            if let Some(img_arc) = icon_img {
                step_chip = step_chip.child(
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded_full()
                        .overflow_hidden()
                        .flex_shrink_0()
                        .bg(rgba_scaled(0x140E14EC, t.alphas.card_alpha))
                        .border_1()
                        .border_color(t.accent_brass_line)
                        .child(
                            img(img_arc)
                                .w_full()
                                .h_full()
                                .rounded_full()
                                .object_fit(ObjectFit::Cover),
                        ),
                );
            }
            step_chip = step_chip.child(
                div()
                    .font_family(FONT_UI)
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_ivory)
                    .whitespace_nowrap()
                    .child(SharedString::from(name.clone())),
            );
            open3_flow = open3_flow.child(step_chip);
        }

        let d_rst = dispatch.clone();
        let has_saved_custom_order = !props.session.current_skill_prio().is_empty();
        let opening_row = div()
            .w_full()
            .flex_shrink_0()
            .min_h(px(28.0))
            .px(px(8.0))
            .py(px(5.5))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .child(open3_flow)
            .when(custom_mode && has_saved_custom_order, |el| {
                el.child(panorama_bevel_control(
                    "mw-sk-dim-reset",
                    BevelSpec::new(px(21.0), BevelTone::Danger)
                        .width(px(24.0))
                        .disabled(t.click_through),
                    t,
                    cycle_arrow_icon(11.0, false, t.text_sand),
                    None,
                    Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                        d_rst(MidwayAction::ResetSkillPrio, w, cx);
                    }),
                ))
            });
        well = well.child(opening_row);
    }

    let total_steps = vms.skill_steps.len();
    for (idx, step) in vms.skill_steps.iter().enumerate() {
        well = well.child(fading_hairline_divider(*t));
        let rank_key = match idx {
            0 => UiKey::MidwaySkillRank1,
            1 => UiKey::MidwaySkillRank2,
            2 => UiKey::MidwaySkillRank3,
            _ => UiKey::MidwaySkillRank4,
        };
        let rank_color = match idx {
            0 => t.accent_gold_crown,
            1 => t.text_sand,
            _ => t.text_ash,
        };

        let skill_rim = if step.is_ultimate {
            t.accent_gold_coin
        } else if idx == 0 {
            t.accent_gold_crown
        } else {
            t.accent_brass_line
        };
        let skill_icon_img = step.icon_id.and_then(|id| props.assets.aug_icon(id));
        let skill_medallion = circular_augment_medallion(skill_icon_img, skill_rim, 24.0, *t);

        let row_body = div()
            .id(ElementId::Name(SharedString::from(format!(
                "mw-sk-row-body-{idx}"
            ))))
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .pl(px(8.0))
            .pr(px(6.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .w(px(36.0))
                    .flex_shrink_0()
                    .font_family(FONT_UI)
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rank_color)
                    .child(SharedString::from(tr(lang, rank_key))),
            )
            .child(skill_medallion)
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
                            .text_size(px(11.5))
                            .line_height(px(15.0))
                            .font_weight(if idx == 0 {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(t.text_ivory)
                            .truncate()
                            .child(SharedString::from(step.display_name.clone())),
                    )
                    .when(step.is_ultimate, |el| {
                        el.child(
                            div()
                                .px(px(4.5))
                                .py(px(1.0))
                                .bg(rgba_scaled(0x40311ED0, t.alphas.card_alpha))
                                .border_1()
                                .border_color(t.accent_gold_rim)
                                .rounded(px(2.0))
                                .font_family(FONT_UI)
                                .text_size(px(9.5))
                                .line_height(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent_gold_crown)
                                .flex_shrink_0()
                                .child(SharedString::from(tr(lang, UiKey::MidwaySkillUltTag))),
                        )
                    }),
            );

        let mut row = div()
            .w_full()
            .h(px(34.0))
            .pr(px(8.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(row_body);

        if custom_mode {
            let key_up = step.slot_id.clone();
            let key_dn = step.slot_id.clone();
            let d_up = dispatch.clone();
            let d_dn = dispatch.clone();
            let up_btn = panorama_bevel_control(
                SharedString::from(format!("mw-sk-up-{idx}")),
                BevelSpec::new(px(20.0), BevelTone::DarkIron)
                    .width(px(22.0))
                    .disabled(idx == 0 || t.click_through),
                t,
                chevron_icon(8.0, 8.0, ChevronDir::Up, t.text_sand),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_up(
                        MidwayAction::MoveSkillPrio {
                            skill_key: key_up.clone(),
                            delta: -1,
                        },
                        w,
                        cx,
                    );
                }),
            );
            let dn_btn = panorama_bevel_control(
                SharedString::from(format!("mw-sk-dn-{idx}")),
                BevelSpec::new(px(20.0), BevelTone::DarkIron)
                    .width(px(22.0))
                    .disabled(idx + 1 >= total_steps || t.click_through),
                t,
                chevron_icon(8.0, 8.0, ChevronDir::Down, t.text_sand),
                None,
                Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                    d_dn(
                        MidwayAction::MoveSkillPrio {
                            skill_key: key_dn.clone(),
                            delta: 1,
                        },
                        w,
                        cx,
                    );
                }),
            );
            row = row.child(div().flex().items_center().gap(px(3.0)).child(up_btn).child(dn_btn));
        }

        well = well.child(row);
    }

    well = well.child(
        div()
            .w_full()
            .h(px(1.0))
            .bg(rgba_scaled(0x523F2B48, t.alphas.border_alpha)),
    );

    div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(header_bar)
        .child(well.with_animation(
            "mw-sec-skills-well",
            Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(0.35 + 0.65 * delta),
        ))
        .into_any_element()
}

// ============================================================================
// Section 1B: All Optional Items Pool (Full Legal Midway Catalog + Recipe Tree)
// ============================================================================

fn render_other_item_row<F>(
    idx: usize,
    item: &RecommendedItem,
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let db = props.midway_db;
    let session = props.session;
    let expanded = session.expanded_items.contains(&item.item_id);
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

    let exp_group = SharedString::from(format!("mw-oth-exp-{idx}"));
    let icon_hover_border = hex_alpha(0xF2C45A, t.alphas.border_alpha);
    let icon_hover_glow = vec![BoxShadow {
        color: rgba_scaled(0xE8BC6652, t.alphas.card_alpha),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(4.5),
        spread_radius: px(0.0),
        inset: false,
    }];

    let mut icon_box = div()
        .relative()
        .w(px(RECIPE_SUB_ICON_W_DIP + 2.0))
        .h(px(RECIPE_SUB_ICON_H_DIP + 2.0))
        .p(px(1.0))
        .bg(t.socket_frame_black)
        .border_1()
        .border_color(if item.craft.completed {
            t.socket_owned_border
        } else if item.has_owned_parts {
            hex_alpha(0x3B7D56, t.alphas.border_alpha)
        } else if item.starred {
            t.accent_gold_rim
        } else {
            hex_alpha(0x463628, t.alphas.border_alpha)
        })
        .rounded(px(1.5))
        .when(!t.click_through, |el| {
            let eg = exp_group.clone();
            let ig = icon_hover_glow.clone();
            el.group_hover(eg, move |s| {
                s.border_color(icon_hover_border).shadow(ig.clone())
            })
        })
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .when_some(props.assets.item_icon(item.icon_id), |el, im| {
            el.child(
                img(im)
                    .w(px(RECIPE_SUB_ICON_W_DIP))
                    .h(px(RECIPE_SUB_ICON_H_DIP))
                    .object_fit(ObjectFit::Fill),
            )
        });
    if is_ant {
        icon_box = icon_box.child(antique_corner_badge());
    }

    let share_str = format_clear_share(item.clear_share, item.clear_count);
    let hover_bg = linear_gradient(
        90.0,
        linear_color_stop(rgba_scaled(0x4C372B74, t.alphas.card_alpha), 0.0),
        linear_color_stop(rgba_scaled(0x2A1F2250, t.alphas.card_alpha), 1.0),
    );
    let press_bg = rgba_scaled(0x160E12BC, t.alphas.card_alpha);

    let row_wash = if item.starred {
        Some(linear_gradient(
            90.0,
            linear_color_stop(rgba_scaled(0xE8BC661E, t.alphas.card_alpha), 0.0),
            linear_color_stop(rgba_scaled(0xE8BC6600, t.alphas.card_alpha), 0.48),
        ))
    } else if expanded {
        Some(rgba_scaled(0x2B1E2064, t.alphas.card_alpha).into())
    } else {
        None
    };

    let mut exp_body = div()
        .id(ElementId::Name(exp_group.clone()))
        .group(exp_group)
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .pl(px(5.0))
        .pr(px(4.0))
        .flex()
        .items_center()
        .gap(px(7.0))
        .child(icon_box)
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
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .font_family(FONT_UI)
                                .text_size(px(11.5))
                                .line_height(px(14.0))
                                .font_weight(if item.starred {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if is_ant {
                                    t.antique_purple
                                } else {
                                    t.text_ivory
                                })
                                .truncate()
                                .child(SharedString::from(name)),
                        )
                        .when_some(item.teammate_aura_note.clone(), |el, note| {
                            el.child(
                                div()
                                    .px(px(4.0))
                                    .bg(rgba_scaled(0x3A2C1FD0, t.alphas.card_alpha))
                                    .border_1()
                                    .border_color(t.accent_brass_line)
                                    .rounded(px(1.5))
                                    .font_family(FONT_UI)
                                    .text_size(px(9.5))
                                    .line_height(px(12.0))
                                    .text_color(t.text_sand)
                                    .flex_shrink_0()
                                    .child(SharedString::from(note)),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.5))
                        .child(double_gold_coins(11.5, 9.0))
                        .child(
                            div()
                                .font_family(FONT_NUM)
                                .font_features(tnum_features())
                                .text_size(px(10.5))
                                .line_height(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent_gold_coin)
                                .child(SharedString::from(format_gold_commas(item.cost))),
                        ),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_end()
                .justify_center()
                .child(
                    div()
                        .font_family(FONT_NUM)
                        .font_features(tnum_features())
                        .text_size(px(11.0))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if item.clear_count > 0 {
                            t.text_sand
                        } else {
                            t.text_muted
                        })
                        .child(SharedString::from(share_str)),
                ),
        );
    if t.click_through {
        exp_body = exp_body.cursor(CursorStyle::Arrow);
    } else {
        exp_body = exp_body
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hover_bg))
            .active(move |s| s.bg(press_bg).pt(px(1.0)))
            .on_click(move |_, w, cx| {
                d_exp(MidwayAction::ToggleExpandItem(iid_exp.clone()), w, cx);
            });
    }

    let main_row = div()
        .w_full()
        .h(px(36.0))
        .pr(px(8.0))
        .when_some(row_wash, |el, bg| el.bg(bg))
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .w(px(2.5))
                .h(px(24.0))
                .rounded_r(px(1.0))
                .flex_shrink_0()
                .when(item.starred, |el| el.bg(t.accent_gold_crown)),
        )
        .child(exp_body)
        .child(panorama_bevel_control(
            SharedString::from(format!("mw-oth-star-{idx}")),
            BevelSpec::new(
                px(24.0),
                if item.starred {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .width(px(24.0))
            .active(item.starred)
            .disabled(t.click_through),
            t,
            star_icon(
                10.0,
                item.starred,
                if item.starred {
                    t.accent_gold_coin
                } else {
                    t.text_ash
                },
            ),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_star(MidwayAction::ToggleItemStar(iid_star.clone()), w, cx);
            }),
        ));

    if !expanded {
        return main_row.into_any_element();
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .pb(px(4.0))
        .child(main_row)
        .child(render_orthogonal_recipe_well(
            &format!("mw-oth-well-{idx}"),
            lang,
            db,
            session,
            &item.item_id,
            &item.zh,
            en_fallback,
            item.cost,
            item.craft.completed,
            item.starred,
            &item.craft,
            false,
            props.assets,
            t,
            dispatch,
        ))
        .into_any_element()
}

/// Expanded body of the nested optional item pool (5-category tab bar + filtered item rows)
/// rendered directly inside `出装推荐`'s recessed dark-wood well below the dual-slot bottom rail.
fn render_inline_other_pool_body<F>(
    all_items: Vec<&RecommendedItem>,
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let db = props.midway_db;
    let session = props.session;

    // 5-category segmented bar (`26.0 DIP`) nestled flush inside the Kits well without outer box framing
    let mut cat_bar = div()
        .w_full()
        .h(px(26.0))
        .px(px(4.0))
        .py(px(2.0))
        .bg(rgba_scaled(0x09060CD8, t.alphas.card_alpha))
        .border_t_1()
        .border_b_1()
        .border_color(rgba_scaled(0x523F2B44, t.alphas.border_alpha))
        .flex()
        .items_center()
        .gap(px(2.0));

    for (ci, cat) in OtherCategory::ALL.into_iter().enumerate() {
        let active = session.other_category == cat;
        let cnt = all_items
            .iter()
            .filter(|it| {
                db.item(&it.item_id)
                    .is_some_and(|raw| item_matches_other_category(raw, cat))
            })
            .count();
        let d_cat = dispatch.clone();
        cat_bar = cat_bar.child(panorama_bevel_control(
            SharedString::from(format!("mw-oth-cat-{ci}")),
            BevelSpec::new(
                px(20.0),
                if active {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkIron
                },
            )
            .active(active)
            .disabled(t.click_through)
            .flex_1(),
            t,
            div()
                .font_family(FONT_UI)
                .font_features(tnum_features())
                .text_size(px(10.5))
                .line_height(px(13.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { t.text_ivory } else { t.text_sand })
                .truncate()
                .child(SharedString::from(format!("{} {cnt}", cat.label(lang))))
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_cat(MidwayAction::SelectOtherCategory(cat), w, cx);
            }),
        ));
    }

    let filtered: Vec<&RecommendedItem> = all_items
        .into_iter()
        .filter(|it| {
            db.item(&it.item_id)
                .is_some_and(|raw| item_matches_other_category(raw, session.other_category))
        })
        .collect();

    let mut list = div().w_full().flex().flex_col();
    for (o_idx, item) in filtered.into_iter().enumerate() {
        if o_idx > 0 {
            list = list.child(fading_hairline_divider(*t));
        }
        list = list.child(render_other_item_row(o_idx, item, props, t, dispatch.clone()));
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(cat_bar)
        .child(list)
        .with_animation(
            "mw-other-pool-body",
            Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
            |el, delta| el.opacity(0.35 + 0.65 * delta),
        )
        .into_any_element()
}

// ============================================================================
// Top Fixed Anchor Area (Hero & Telemetry Stage, Archetypes, Banner, Guide)
// ============================================================================

fn render_hero_stage_header<F>(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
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
    let show_back = session.phase == GamePhase::HeroSelection
        && session.manual_hero_preview
        && !session.hero_pick_recs.is_empty();

    let portrait_hover_border = hex_alpha(0xF2C45A, t.alphas.border_alpha);
    let portrait_hover_glow = vec![BoxShadow {
        color: rgba_scaled(0xE8BC6652, t.alphas.card_alpha),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(5.0),
        spread_radius: px(0.0),
        inset: false,
    }];
    let portrait_frame = div()
        .w(px(HERO_PORTRAIT_W_DIP + 4.0))
        .h(px(HERO_PORTRAIT_H_DIP + 4.0))
        .p(px(1.0))
        .bg(t.socket_frame_black)
        .border_1()
        .border_color(hex_alpha(0x9E7D50, t.alphas.border_alpha))
        .rounded(px(1.5))
        .when(!t.click_through, |el| {
            let phg = portrait_hover_glow.clone();
            el.group_hover("mw-hero-selector", move |s| {
                s.border_color(portrait_hover_border).shadow(phg.clone())
            })
        })
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .when_some(
            hero_id.and_then(|id| props.assets.hero_portrait(id)),
            |el, im| {
                el.child(
                    img(im)
                        .w(px(HERO_PORTRAIT_W_DIP))
                        .h(px(HERO_PORTRAIT_H_DIP))
                        .object_fit(ObjectFit::Fill),
                )
            },
        );

    let d_picker = dispatch.clone();
    let hero_btn_hover = linear_gradient(
        90.0,
        linear_color_stop(rgba_scaled(0x46342C70, t.alphas.card_alpha), 0.0),
        linear_color_stop(rgba_scaled(0x2A1F2248, t.alphas.card_alpha), 1.0),
    );
    let hero_btn_press = rgba_scaled(0x160E12BC, t.alphas.card_alpha);
    let mut hero_plaque = div()
        .id("mw-hero-selector")
        .group("mw-hero-selector")
        .h(px(HERO_POD_H_DIP - 2.0))
        .px(px(3.0))
        .rounded(px(2.0))
        .flex()
        .items_center()
        .gap(px(9.0))
        .child(portrait_frame)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .font_family(FONT_DISPLAY)
                        .text_size(px(15.0))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_ivory)
                        .truncate()
                        .child(SharedString::from(h_name)),
                )
                .child(chevron_icon(10.0, 10.0, ChevronDir::Down, t.accent_gold_rim)),
        );
    if t.click_through {
        hero_plaque = hero_plaque.cursor(CursorStyle::Arrow);
    } else {
        hero_plaque = hero_plaque
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.bg(hero_btn_hover))
            .active(move |s| s.bg(hero_btn_press).pt(px(1.0)))
            .on_click(move |_, w, cx| {
                d_picker(MidwayAction::OpenHeroPicker, w, cx);
            });
    }

    let mut left_cluster = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .min_w(px(0.0))
        .child(hero_plaque);

    if show_back {
        let d_back = dispatch;
        left_cluster = left_cluster.child(panorama_bevel_control(
            "mw-back-picks",
            BevelSpec::new(px(24.0), BevelTone::DarkIron),
            t,
            div()
                .px(px(7.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(chevron_icon(6.5, 8.5, ChevronDir::Left, t.accent_gold_rim))
                .child(
                    div()
                        .font_family(FONT_UI)
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_sand)
                        .whitespace_nowrap()
                        .child(SharedString::from(tr(lang, UiKey::MidwayBackToPicks))),
                )
                .into_any_element(),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_back(MidwayAction::BackToHeroPicks, w, cx);
            }),
        ));
    }

    // Right sunken obsidian telemetry well:
    // - `R{round}` ONLY when `round_confirmed || live_match_active`
    // - `[double_gold_coins] {gold}` ONLY when `live_match_active == true` (zero fake idle gold)
    // - When disconnected/idle, omit top pill completely (footer status bar is the single connection indicator)
    let show_round = session.round_confirmed || session.live_match_active;
    let show_gold = session.live_match_active;
    let telemetry_el: Option<AnyElement> = if show_round || show_gold {
        let mut well = div()
            .h(px(30.0))
            .px(px(10.0))
            .bg(t.well_obsidian)
            .border_1()
            .border_color(hex_alpha(0x523F2E, t.alphas.border_alpha))
            .rounded(px(2.0))
            .shadow(t.well_inset_shadow())
            .flex()
            .items_center()
            .gap(px(9.0))
            .flex_shrink_0();

        if show_round {
            well = well.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.5))
                    .child(stage_shield_icon(11.5, 12.5, t.accent_gold_rim))
                    .child(
                        div()
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent_gold_crown)
                            .child(SharedString::from(format!("R{}", session.round))),
                    ),
            );
        }
        if show_round && show_gold {
            well = well.child(
                div()
                    .h(px(16.0))
                    .flex()
                    .child(
                        div()
                            .w(px(1.0))
                            .h_full()
                            .bg(hex_alpha(0x050408, t.alphas.border_alpha)),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h_full()
                            .bg(hex_alpha(0x463628, t.alphas.border_alpha)),
                    ),
            );
        }
        if show_gold {
            well = well.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(double_gold_coins(15.0, 12.0))
                    .child(
                        div()
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(13.5))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent_gold_coin)
                            .child(SharedString::from(format_gold_commas(session.gold))),
                    ),
            );
        }
        Some(well.into_any_element())
    } else {
        None
    };

    div()
        .w_full()
        .h(px(HERO_POD_H_DIP))
        .px(px(CONTENT_PAD_X_DIP + 2.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(left_cluster)
        .when_some(telemetry_el, |el, tel| el.child(tel))
        .into_any_element()
}

fn render_archetype_plaques<F>(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> Option<AnyElement>
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let session = props.session;
    if session.visible_archetypes.is_empty() {
        return None;
    }
    let lang = props.lang;
    let mut row = div()
        .w_full()
        .h(px(MIDWAY_ARCH_CAPSULE_H_DIP))
        .flex()
        .items_center()
        .gap(px(4.0));

    for cap in &session.visible_archetypes {
        let active = cap.id == session.selected_archetype_id;
        let aid = cap.id.clone();
        let d_a = dispatch.clone();
        let label = archetype_name(lang, &cap.id, &cap.name_zh);
        let pct_str = format_share_int(cap.clear_share);

        let face = div()
            .px(px(if active { 16.0 } else { 10.0 }))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .overflow_hidden()
            .child(
                div()
                    .font_family(FONT_DISPLAY)
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active { t.text_ivory } else { t.text_sand })
                    .truncate()
                    .child(SharedString::from(label)),
            )
            .child(
                div()
                    .font_family(FONT_NUM)
                    .font_features(tnum_features())
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        t.accent_gold_coin
                    } else {
                        t.text_ash
                    })
                    .flex_shrink_0()
                    .child(SharedString::from(pct_str)),
            )
            .into_any_element();

        // Scalloped antique-brass theater plaque (active = warm lit brass + rivets; idle = quiet notched plum-bronze)
        row = row.child(theater_plaque_control(
            SharedString::from(format!("mw-arch-{}", cap.id)),
            px(MIDWAY_ARCH_CAPSULE_H_DIP),
            active,
            active,
            true,
            t,
            face,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_a(MidwayAction::SelectArchetype(aid.clone()), w, cx);
            }),
        ));
    }

    Some(row.into_any_element())
}

/// Borderless playstyle core inscription directly on dark timber (`18.0..32.0 DIP`, zero `...`).
fn render_guide_inscription(props: &MidwayViewProps<'_>, t: &PanoramaTheme) -> Option<AnyElement> {
    let session = props.session;
    let active_role_key = session
        .visible_archetypes
        .iter()
        .find(|c| c.id == session.selected_archetype_id)
        .map(|c| c.role_archetype.key())
        .unwrap_or("physical");
    let guide_str = archetype_guide(
        props.lang,
        &session.selected_archetype_id,
        session.active_guide_zh(props.midway_db),
        active_role_key,
    );
    if guide_str.trim().is_empty() {
        return None;
    }

    Some(
        div()
            .w_full()
            .px(px(2.0))
            .min_h(px(18.0))
            .max_h(px(34.0))
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .border_l_2()
                    .border_color(t.accent_gold_crown)
                    .pl(px(7.0))
                    .font_family(FONT_UI)
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_sand)
                    .child(SharedString::from(guide_str)),
            )
            .into_any_element(),
    )
}

// ============================================================================
// Hero Selection Opening Recommendations & 31-Hero 6-Column IME Picker Modal
// ============================================================================

fn render_opening_hero_recs<F>(
    props: &MidwayViewProps<'_>,
    t: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let lang = props.lang;
    let db = props.midway_db;
    let mut col = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .w_full()
                .h(px(18.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.5))
                        .child(diamond_emblem(6.5, t.accent_gold_crown))
                        .child(
                            div()
                                .font_family(FONT_DISPLAY)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_ivory)
                                .child(SharedString::from(tr(lang, UiKey::HeroRecsTitle))),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .ml(px(10.0))
                        .h(px(1.0))
                        .bg(linear_gradient(
                            90.0,
                            linear_color_stop(rgba_scaled(0x9E8056B8, t.alphas.border_alpha), 0.0),
                            linear_color_stop(rgba_scaled(0x9E805600, t.alphas.border_alpha), 1.0),
                        )),
                ),
        );

    for (i, rec) in props.session.hero_pick_recs.iter().enumerate() {
        let npc = rec.hero_npc.clone();
        let d_sel = dispatch.clone();
        let r_name = hero_display_name(lang, db, &rec.hero_npc);
        let hid = if rec.hero_id != 0 {
            Some(rec.hero_id)
        } else {
            resolve_hero_id(props.hero_db, &rec.hero_npc)
        };
        let tone = if i == 0 {
            BevelTone::RivetedBronzeActive
        } else {
            BevelTone::DarkSlate
        };

        let portrait = div()
            .w(px(62.0))
            .h(px(36.0))
            .p(px(1.0))
            .bg(t.socket_frame_black)
            .border_1()
            .border_color(if i == 0 {
                t.accent_gold_rim
            } else {
                hex_alpha(0x3B3046, t.alphas.border_alpha)
            })
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .when_some(
                hid.and_then(|id| props.assets.hero_portrait(id)),
                |el, im| {
                    el.child(
                        img(im)
                            .w(px(60.0))
                            .h(px(34.0))
                            .object_fit(ObjectFit::Fill),
                    )
                },
            );

        let face = div()
            .w_full()
            .px(px(8.0))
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
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(20.0))
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(11.5))
                            .line_height(px(15.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if i == 0 {
                                t.accent_gold_coin
                            } else {
                                t.text_sand
                            })
                            .flex_shrink_0()
                            .child(SharedString::from(format!("#{}", i + 1))),
                    )
                    .child(portrait)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(px(1.5))
                            .child(
                                div()
                                    .font_family(FONT_UI)
                                    .text_size(px(13.0))
                                    .line_height(px(17.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_ivory)
                                    .truncate()
                                    .child(SharedString::from(r_name)),
                            )
                            .when(!rec.reason(lang).is_empty(), |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .max_h(px(28.0))
                                        .overflow_hidden()
                                        .font_family(FONT_UI)
                                        .text_size(px(10.5))
                                        .line_height(px(13.5))
                                        .text_color(t.text_sand)
                                        .child(SharedString::from(rec.reason(lang))),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .items_end()
                    .justify_center()
                    .child(
                        div()
                            .font_family(FONT_NUM)
                            .font_features(tnum_features())
                            .text_size(px(13.5))
                            .line_height(px(17.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if i == 0 {
                                t.accent_gold_coin
                            } else if rec.score >= 0.05 {
                                t.text_emerald_bright
                            } else if rec.score <= -0.05 {
                                t.text_dire_red
                            } else {
                                t.text_ivory
                            })
                            .child(SharedString::from(format_win_lift(rec.score))),
                    ),
            )
            .into_any_element();

        let card_h = if rec.reason(lang).is_empty() { 46.0 } else { 54.0 };
        col = col.child(panorama_bevel_control(
            SharedString::from(format!("mw-pick-rec-{i}")),
            BevelSpec::new(px(card_h), tone).active(i == 0),
            t,
            face,
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_sel(MidwayAction::SelectHero(npc.clone()), w, cx);
            }),
        ));
    }

    col.into_any_element()
}

fn render_hero_picker_modal<F>(
    props: &MidwayViewProps<'_>,
    base_theme: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let t = base_theme.for_popover();
    let lang = props.lang;
    let db = props.midway_db;
    let session = props.session;
    let matches = search_midway_heroes(db, &props.transient.hero_query);

    let mut grid_cells = div()
        .w_full()
        .grid()
        .grid_cols(6)
        .gap(px(4.0));

    for h in &matches {
        let npc = h.npc.clone();
        let d_h = dispatch.clone();
        let hid = resolve_hero_id(props.hero_db, &h.npc);
        let h_label = hero_name(lang, &h.npc, &h.zh, &h.en);
        let selected = h.npc == session.hero_npc;

        let tile_face = div()
            .w_full()
            .h_full()
            .px(px(2.0))
            .py(px(2.5))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(
                div()
                    .w(px(56.0))
                    .h(px(32.5))
                    .p(px(1.0))
                    .bg(t.socket_frame_black)
                    .border_1()
                    .border_color(if selected {
                        t.accent_gold_coin
                    } else {
                        hex_alpha(0x523F2E, t.alphas.border_alpha)
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(hid.and_then(|id| props.assets.hero_portrait(id)), |el, im| {
                        el.child(
                            img(im)
                                .w(px(54.0))
                                .h(px(30.5))
                                .object_fit(ObjectFit::Fill),
                        )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .font_family(FONT_UI)
                    .text_size(px(10.5))
                    .line_height(px(13.0))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if selected {
                        t.accent_gold_coin
                    } else {
                        t.text_ivory
                    })
                    .text_center()
                    .truncate()
                    .child(SharedString::from(h_label)),
            )
            .into_any_element();

        grid_cells = grid_cells.child(panorama_bevel_control(
            SharedString::from(format!("mw-hp-{}", h.short)),
            BevelSpec::new(
                px(52.0),
                if selected {
                    BevelTone::RivetedBronzeActive
                } else {
                    BevelTone::DarkSlate
                },
            )
            .active(selected)
            .flex_1(),
            &t,
            tile_face,
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_h(MidwayAction::SelectHero(npc.clone()), w, cx);
            }),
        ));
    }

    let grid = div()
        .id("mw-hero-grid")
        .w_full()
        .h(px(368.0))
        .overflow_y_scroll()
        .child(grid_cells);

    let d_bg = dispatch.clone();
    let d_x = dispatch;

    let search_bar = div()
        .w_full()
        .h(px(32.0))
        .px(px(8.0))
        .bg(t.well_obsidian)
        .border_1()
        .border_color(t.accent_gold_rim)
        .rounded(px(1.0))
        .shadow(t.well_inset_shadow())
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(topbar_icon(TopbarIcon::Search, t.accent_gold_rim))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .font_family(FONT_UI)
                .text_size(px(12.5))
                .text_color(t.text_ivory)
                .child(Input::new(props.hero_search_input).appearance(false)),
        )
        .child(panorama_bevel_control(
            "mw-hero-picker-close",
            BevelSpec::new(px(22.0), BevelTone::Danger).width(px(22.0)),
            &t,
            topbar_icon(TopbarIcon::Close, t.text_sand),
            None,
            Some(move |_: &gpui::ClickEvent, w: &mut Window, cx: &mut App| {
                d_x(MidwayAction::CloseHeroPicker, w, cx);
            }),
        ));

    div()
        .id("mw-hero-picker-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x050408A8))
        .pt(px(8.0))
        .px(px(10.0))
        .flex()
        .flex_col()
        .items_center()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            d_bg(MidwayAction::CloseHeroPicker, w, cx);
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
                        .child(grid),
                )
                .child(outer_shell_molding_overlay(t))
                .with_animation(
                    "mw-hero-picker-enter",
                    Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                    |el, delta| el.opacity(0.35 + 0.65 * delta),
                ),
        )
        .into_any_element()
}

// ============================================================================
// Public Mode 2 Entry Point
// ============================================================================

/// Render the full Mode 2 Midway body (fixed hero anchor + single-scroll 5-section stage + IME picker).
pub fn render_midway_body<F>(
    props: &MidwayViewProps<'_>,
    theme: &PanoramaTheme,
    dispatch: F,
) -> AnyElement
where
    F: Fn(MidwayAction, &mut Window, &mut App) + Clone + 'static,
{
    let session = props.session;
    let in_hero_pick_view = session.phase == GamePhase::HeroSelection
        && !session.manual_hero_preview
        && !session.hero_pick_recs.is_empty();

    let fixed_top = div()
        .w_full()
        .flex_shrink_0()
        .pt(px(3.0))
        .pb(px(3.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(render_hero_stage_header(props, theme, dispatch.clone()));

    let mut scroll_stage = div()
        .id("midway-main-scroll")
        .track_scroll(props.scroll_handle)
        .size_full()
        .overflow_y_scroll()
        .pl(px(CONTENT_PAD_X_DIP))
        .pr(px(CONTENT_PAD_X_DIP + 3.0))
        .pt(px(2.0))
        .pb(px(8.0))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .font_family(FONT_UI);

    if in_hero_pick_view {
        scroll_stage = scroll_stage.child(render_opening_hero_recs(props, theme, dispatch.clone()));
    } else {
        if let Some(arch_row) = render_archetype_plaques(props, theme, dispatch.clone()) {
            scroll_stage = scroll_stage.child(div().w_full().flex_shrink_0().child(arch_row));
        }
        if let Some(guide) = render_guide_inscription(props, theme) {
            scroll_stage = scroll_stage.child(div().w_full().flex_shrink_0().child(guide));
        }
        let vms = build_midway_section_vms(
            props.midway_db,
            session,
            &session.board,
            props.lang,
        );
        scroll_stage = scroll_stage
            .child(div().w_full().flex_shrink_0().child(render_section_kits(props, theme, dispatch.clone())))
            .child(div().w_full().flex_shrink_0().child(render_section_augments(props, &vms, theme, dispatch.clone())))
            .child(div().w_full().flex_shrink_0().child(render_section_skill_route(props, &vms, theme, dispatch.clone())))
            .child(div().w_full().flex_shrink_0().child(crate::platform::gpui_perk_blueprint::render_section_perk_tree_48(props, theme, dispatch.clone())));
    }

    let scroll_host = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .child(scroll_stage)
        .child(panorama_scrollbar_indicator(
            props.scroll_handle.clone(),
            *theme,
        ));

    let mut root = div()
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex()
        .flex_col()
        .child(fixed_top)
        .child(scroll_host);

    if props.transient.hero_picker_open {
        root = root.child(render_hero_picker_modal(props, theme, dispatch));
    }

    root.into_any_element()
}
