//! Catfood 2.0 × Dota 2 Panorama unified interactive controls.
//!
//! Binds directly to `FULCRUM_DOTA_DARK` (`uses_specular_top_rim`, `uses_ambient_glow`,
//! `uses_pressed_pit`, `press_translate_y_px`, `glow_soft`, `danger_glow`, `shadow_pressed`):
//! - Crisp 1px specular top rim + clean 1px modern border (eliminating bulky 2px legacy bevel slabs).
//! - Unified single hover state across all clickable targets (lifted surface + brighter specular rim
//!   + restrained ambient micro-glow, keeping high-contrast light ivory text with zero clash).
//! - Tactile pressed pit inset shadow + subtle vertical settle on active press.

use gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, rgba,
    AnyElement, App, Background, BoxShadow, ClickEvent, CursorStyle, ElementId, Hsla,
    InteractiveElement, IntoElement, ParentElement, PathBuilder, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::platform::gpui_bevel::icons::fold_chevron_icon;
use crate::platform::gpui_bevel::shell::{paint_domed_rivet, side_rivets_overlay};
use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, shadow_specs_to_gpui, token_hsla, PanoramaTheme,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BevelTone {
    /// Standard dark iron control (`bg_surface_1 -> bg_canvas`).
    DarkIron,
    /// Quiet charcoal-slate plaque for unselected archetypes (`bg_surface_2 -> bg_surface_1`).
    DarkSlate,
    /// Warm dark bronze folding bar (`bg_surface_3 -> bg_surface_1`).
    DarkBronzeBar,
    /// Active weathered bronze plaque (`bg_active`).
    RivetedBronzeActive,
    /// Crimson velvet + luminous gold specular crown active mode plaque (`accent_tint`).
    CrimsonVelvetGold,
    /// Warm lit buyable-gold face strictly for affordable parts & available updates (`warn_bg`).
    BuyableGold,
    /// Deep matte emerald recessed face for owned components (`ok_bg`).
    OwnedEmerald,
    /// Dark iron at rest transitioning to crimson border & fill on hover (Close / Reset).
    Danger,
    /// Permanently crimson-tinted danger/alert surface (`danger_bg`).
    DangerCrimson,
}

/// Optional externally driven interaction state (used by Window 3 floating click-through shell
/// when Window 2 has `WS_EX_TRANSPARENT`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExternalControlState {
    pub hovered: bool,
    pub pressed: bool,
    /// Optional explicit bright-gold border override (active click-through readability lock).
    pub luminous_gold_rim: bool,
}

struct ControlPalette {
    face_bg: Background,
    top_rim: Hsla,
    side_border: Hsla,
    bottom_border: Hsla,
    hover_face_bg: Background,
    hover_top_rim: Hsla,
    hover_side_border: Hsla,
    pressed_face_bg: Background,
    pressed_top_rim: Hsla,
    top_rim_px: f32,
}

fn tone_palette(
    tone: BevelTone,
    active: bool,
    luminous_gold_rim: bool,
    theme: &PanoramaTheme,
) -> ControlPalette {
    let ca = theme.alphas.card_alpha;
    let ba = theme.alphas.border_alpha;
    let p = &theme.catfood.palette;

    let mut pal = if theme.is_draft_slate() {
        let pressed_rim = theme.specular_pressed;
        match tone {
            BevelTone::CrimsonVelvetGold => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x223142, ca), 0.0),
                    linear_color_stop(hex_alpha(0x141E29, ca), 1.0),
                ),
                top_rim: hex_alpha(0xDFBA68, ba),
                side_border: hex_alpha(0x465D75, ba),
                bottom_border: hex_alpha(0x101720, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2C4054, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1A2736, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0xF0CC7A, ba),
                hover_side_border: hex_alpha(0x6C8EB0, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x18232F, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0E151D, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.5,
            },
            BevelTone::RivetedBronzeActive => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x243342, ca), 0.0),
                    linear_color_stop(hex_alpha(0x16202B, ca), 1.0),
                ),
                top_rim: if active {
                    hex_alpha(0xDFBA68, ba)
                } else {
                    theme.specular_top
                },
                side_border: hex_alpha(0x3E5266, ba),
                bottom_border: hex_alpha(0x0E141C, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2E4255, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1D2B38, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0xF0CC7A, ba),
                hover_side_border: hex_alpha(0x627F9C, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1B2632, ca), 0.0),
                    linear_color_stop(hex_alpha(0x101720, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DarkBronzeBar => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1B2530, ca), 0.0),
                    linear_color_stop(hex_alpha(0x11171F, ca), 1.0),
                ),
                top_rim: theme.specular_top,
                side_border: theme.line_subtle,
                bottom_border: hex_alpha(0x0B1016, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x243241, ca), 0.0),
                    linear_color_stop(hex_alpha(0x17212C, ca), 1.0),
                ),
                hover_top_rim: theme.specular_hover,
                hover_side_border: theme.line_default,
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x141C24, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0C1117, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::BuyableGold => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2E2A1F, ca), 0.0),
                    linear_color_stop(hex_alpha(0x191815, ca), 1.0),
                ),
                top_rim: hex_alpha(0xDFBA68, ba),
                side_border: hex_alpha(0x9E8148, ba),
                bottom_border: hex_alpha(0x16130D, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3B3424, ca), 0.0),
                    linear_color_stop(hex_alpha(0x221F19, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0xF5D482, ba),
                hover_side_border: hex_alpha(0xC9A45C, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x231F16, ca), 0.0),
                    linear_color_stop(hex_alpha(0x14120E, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::OwnedEmerald => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x122A21, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0A1713, ca), 1.0),
                ),
                top_rim: hex_alpha(0x3BD07E, ba),
                side_border: hex_alpha(0x247D4E, ba),
                bottom_border: hex_alpha(0x08120E, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x18382B, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0E211A, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0x5EE89D, ba),
                hover_side_border: hex_alpha(0x33A668, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x0E2019, ca), 0.0),
                    linear_color_stop(hex_alpha(0x08120F, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::Danger => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x19212A, ca), 0.0),
                    linear_color_stop(hex_alpha(0x10161D, ca), 1.0),
                ),
                top_rim: theme.specular_top,
                side_border: theme.line_subtle,
                bottom_border: hex_alpha(0x0A0F14, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x521F24, ca), 0.0),
                    linear_color_stop(hex_alpha(0x321015, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0xF06B5E, ba),
                hover_side_border: hex_alpha(0xB83A32, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3D1519, ca), 0.0),
                    linear_color_stop(hex_alpha(0x240B0E, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DangerCrimson => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x40181C, ca), 0.0),
                    linear_color_stop(hex_alpha(0x240D11, ca), 1.0),
                ),
                top_rim: hex_alpha(0xE8584B, ba),
                side_border: hex_alpha(0x9C312B, ba),
                bottom_border: hex_alpha(0x16080A, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x542025, ca), 0.0),
                    linear_color_stop(hex_alpha(0x331217, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0xFF7B6E, ba),
                hover_side_border: hex_alpha(0xC9453D, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x331216, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1B090C, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DarkSlate => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1C2632, ca), 0.0),
                    linear_color_stop(hex_alpha(0x121922, ca), 1.0),
                ),
                top_rim: if active {
                    hex_alpha(0xDFBA68, ba)
                } else {
                    theme.specular_top
                },
                side_border: if active {
                    hex_alpha(0x8E7442, ba)
                } else {
                    theme.line_subtle
                },
                bottom_border: hex_alpha(0x0A0F14, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x263445, ca), 0.0),
                    linear_color_stop(hex_alpha(0x18222E, ca), 1.0),
                ),
                hover_top_rim: theme.specular_hover,
                hover_side_border: theme.line_default,
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x151D26, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0D131A, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DarkIron => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x17202A, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0F151D, ca), 1.0),
                ),
                top_rim: if active {
                    hex_alpha(0xDFBA68, ba)
                } else {
                    theme.specular_top
                },
                side_border: if active {
                    hex_alpha(0x8E7442, ba)
                } else {
                    theme.line_subtle
                },
                bottom_border: hex_alpha(0x0A0F14, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x222F3E, ca), 0.0),
                    linear_color_stop(hex_alpha(0x151F2A, ca), 1.0),
                ),
                hover_top_rim: theme.specular_hover,
                hover_side_border: theme.line_default,
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x121922, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0B1016, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
        }
    } else {
        // Midway of Madness: Catfood 2.0 `FULCRUM_DOTA_DARK` tokens
        let pressed_rim = theme.specular_pressed;
        match tone {
            BevelTone::CrimsonVelvetGold => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.accent_tint.with_alpha(1.0), ca), 0.0),
                    linear_color_stop(hex_alpha(0x2B0E16, ca), 1.0),
                ),
                top_rim: token_hsla(p.accent_hover, ba),
                side_border: token_hsla(p.line_default.with_alpha(0.75), ba),
                bottom_border: hex_alpha(0x18090E, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x632232, ca), 0.0),
                    linear_color_stop(hex_alpha(0x38121D, ca), 1.0),
                ),
                hover_top_rim: token_hsla(p.accent_ink_hover, ba),
                hover_side_border: token_hsla(p.line_strong, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x401520, ca), 0.0),
                    linear_color_stop(hex_alpha(0x220B11, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.5,
            },
            BevelTone::RivetedBronzeActive => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_active.with_alpha(1.0), ca), 0.0),
                    linear_color_stop(hex_alpha(0x2C211B, ca), 1.0),
                ),
                top_rim: if active {
                    token_hsla(p.accent_hover, ba)
                } else {
                    theme.specular_top
                },
                side_border: token_hsla(p.line_default.with_alpha(0.72), ba),
                bottom_border: hex_alpha(0x16100C, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x5C4636, ca), 0.0),
                    linear_color_stop(hex_alpha(0x382A21, ca), 1.0),
                ),
                hover_top_rim: token_hsla(p.accent_ink, ba),
                hover_side_border: token_hsla(p.line_strong, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3B2C22, ca), 0.0),
                    linear_color_stop(hex_alpha(0x231A15, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DarkBronzeBar => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_3, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 1.0),
                ),
                top_rim: theme.specular_top,
                side_border: theme.line_subtle,
                bottom_border: hex_alpha(0x120D14, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x38222B, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 1.0),
                ),
                hover_top_rim: theme.specular_hover,
                hover_side_border: theme.line_default,
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_canvas, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::BuyableGold => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.warn_bg.with_alpha(1.0), ca), 0.0),
                    linear_color_stop(hex_alpha(0x241C14, ca), 1.0),
                ),
                top_rim: token_hsla(p.accent_hover, ba),
                side_border: token_hsla(p.warn_line, ba),
                bottom_border: hex_alpha(0x1D150B, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x524026, ca), 0.0),
                    linear_color_stop(hex_alpha(0x30251A, ca), 1.0),
                ),
                hover_top_rim: token_hsla(p.accent_ink_hover, ba),
                hover_side_border: token_hsla(p.line_strong, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x342818, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1C150E, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::OwnedEmerald => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.ok_bg.with_alpha(1.0), ca), 0.0),
                    linear_color_stop(hex_alpha(0x0A140F, ca), 1.0),
                ),
                top_rim: token_hsla(p.ok, ba),
                side_border: token_hsla(p.ok_line, ba),
                bottom_border: hex_alpha(0x08120C, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x172D20, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0E1D15, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0x6CE090, ba),
                hover_side_border: token_hsla(p.ok, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x0D1A12, ca), 0.0),
                    linear_color_stop(hex_alpha(0x08100C, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::Danger => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 1.0),
                ),
                top_rim: theme.specular_top,
                side_border: theme.line_subtle,
                bottom_border: hex_alpha(0x0E0A12, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x5C2229, ca), 0.0),
                    linear_color_stop(hex_alpha(0x3B1318, ca), 1.0),
                ),
                hover_top_rim: token_hsla(p.danger, ba),
                hover_side_border: token_hsla(p.danger_line, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.danger_active_bg, ca), 0.0),
                    linear_color_stop(hex_alpha(0x290D10, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DangerCrimson => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.danger_bg.with_alpha(1.0), ca), 0.0),
                    linear_color_stop(hex_alpha(0x2B0F14, ca), 1.0),
                ),
                top_rim: token_hsla(p.danger, ba),
                side_border: token_hsla(p.danger_line, ba),
                bottom_border: hex_alpha(0x1A090C, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x5E242C, ca), 0.0),
                    linear_color_stop(hex_alpha(0x3B151B, ca), 1.0),
                ),
                hover_top_rim: hex_alpha(0xFF9485, ba),
                hover_side_border: token_hsla(p.danger, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3A1419, ca), 0.0),
                    linear_color_stop(hex_alpha(0x200A0D, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DarkSlate => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 1.0),
                ),
                top_rim: if active {
                    token_hsla(p.accent, ba)
                } else {
                    theme.specular_top
                },
                side_border: if active {
                    theme.line_default
                } else {
                    theme.line_subtle
                },
                bottom_border: hex_alpha(0x0E0A12, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2D2234, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 1.0),
                ),
                hover_top_rim: theme.specular_hover,
                hover_side_border: theme.line_default,
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_canvas, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
            BevelTone::DarkIron => ControlPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_canvas, ca), 1.0),
                ),
                top_rim: if active {
                    token_hsla(p.accent, ba)
                } else {
                    theme.specular_top
                },
                side_border: if active {
                    theme.line_default
                } else {
                    theme.line_subtle
                },
                bottom_border: hex_alpha(0x0D0A10, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2B2032, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 1.0),
                ),
                hover_top_rim: theme.specular_hover,
                hover_side_border: theme.line_default,
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_sunken, ca), 1.0),
                ),
                pressed_top_rim: pressed_rim,
                top_rim_px: 1.0,
            },
        }
    };

    if luminous_gold_rim {
        let gold = token_hsla(p.accent_ink, 1.0);
        pal.top_rim = gold;
        pal.side_border = gold;
        pal.hover_top_rim = token_hsla(p.accent_ink_hover, 1.0);
        pal.hover_side_border = gold;
    }

    pal
}

/// Configuration for `panorama_bevel_control`.
#[derive(Clone, Copy, Debug)]
pub struct BevelSpec {
    pub width: Option<Pixels>,
    pub height: Pixels,
    pub tone: BevelTone,
    pub active: bool,
    pub disabled: bool,
    pub disabled_opacity: f32,
    pub side_rivets: bool,
    pub flex_grow: bool,
    pub ext: ExternalControlState,
}

impl BevelSpec {
    pub fn new(height: Pixels, tone: BevelTone) -> Self {
        Self {
            width: None,
            height,
            tone,
            active: false,
            disabled: false,
            disabled_opacity: 0.42,
            side_rivets: false,
            flex_grow: false,
            ext: ExternalControlState::default(),
        }
    }

    pub fn width(mut self, w: Pixels) -> Self {
        self.width = Some(w);
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn disabled_opacity(mut self, opacity: f32) -> Self {
        self.disabled_opacity = opacity;
        self
    }

    pub fn side_rivets(mut self, side_rivets: bool) -> Self {
        self.side_rivets = side_rivets;
        self
    }

    pub fn flex_1(mut self) -> Self {
        self.flex_grow = true;
        self
    }

    pub fn external(mut self, ext: ExternalControlState) -> Self {
        self.ext = ext;
        self
    }
}

/// Unified Catfood 2.0 × Dota 2 Panorama interactive control:
/// - Crisp 1px optical specular top rim (`uses_specular_top_rim`) + clean 1px modern border.
/// - Restrained Catfood 2.0 ambient hover micro-glow (`uses_ambient_glow`) & lifted surface.
/// - Pressed pit inset shadow (`uses_pressed_pit`) + 1px physical settle (`press_translate_y_px`).
/// - Strict release-inside-hitbox click semantics via GPUI stateful `on_click`.
pub fn panorama_bevel_control<F>(
    id: impl Into<SharedString>,
    spec: BevelSpec,
    theme: &PanoramaTheme,
    face_content: AnyElement,
    overlay_child: Option<AnyElement>,
    on_click: Option<F>,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let pal = tone_palette(spec.tone, spec.active, spec.ext.luminous_gold_rim, theme);

    let ext_pressed = spec.ext.pressed && !spec.disabled;
    let ext_hovered = spec.ext.hovered && !spec.disabled && !ext_pressed;
    let press_dy = theme.catfood.material.press_translate_y_px;

    let mut outer = div()
        .id(ElementId::Name(id_str.clone()))
        .group(id_str.clone())
        .relative()
        .h(spec.height)
        .rounded(px(2.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .bg(pal.bottom_border);

    if let Some(w) = spec.width {
        outer = outer.w(w).flex_shrink_0();
    } else if spec.flex_grow {
        outer = outer.flex_1().min_w(px(0.0));
    }

    if spec.disabled {
        outer = outer
            .opacity(spec.disabled_opacity)
            .cursor(CursorStyle::Arrow);
    } else {
        let hover_shadow = if theme.catfood.material.uses_ambient_glow {
            match spec.tone {
                BevelTone::Danger | BevelTone::DangerCrimson => {
                    shadow_specs_to_gpui(theme.catfood.palette.danger_glow, theme.alphas.border_alpha * 0.65)
                }
                BevelTone::OwnedEmerald => vec![BoxShadow {
                    color: token_hsla(theme.catfood.palette.ok.with_alpha(0.28), theme.alphas.border_alpha),
                    offset: Point::new(px(0.0), px(0.0)),
                    blur_radius: px(8.0),
                    spread_radius: px(0.0),
                    inset: false,
                }],
                _ if theme.is_draft_slate() => vec![BoxShadow {
                    color: if spec.active {
                        rgba_scaled(0xDFBA6844, theme.alphas.border_alpha)
                    } else {
                        rgba_scaled(0x7DA8D43C, theme.alphas.border_alpha)
                    },
                    offset: Point::new(px(0.0), px(0.0)),
                    blur_radius: px(8.0),
                    spread_radius: px(0.0),
                    inset: false,
                }],
                _ => shadow_specs_to_gpui(theme.catfood.palette.glow_soft, theme.alphas.border_alpha * 0.65),
            }
        } else {
            Vec::new()
        };
        let active_shadow = theme.pressed_pit_shadow();

        outer = outer
            .cursor(CursorStyle::PointingHand)
            .hover({
                let hs = hover_shadow.clone();
                move |s| s.shadow(hs.clone())
            })
            .active(move |s| s.shadow(active_shadow.clone()));
        if ext_hovered && !hover_shadow.is_empty() {
            outer = outer.shadow(hover_shadow);
        }
        if let Some(cb) = on_click {
            outer = outer.on_click(cb);
        }
    }

    let mut top_bar = div()
        .id((id_str.clone(), 1usize))
        .w_full()
        .h(px(pal.top_rim_px))
        .flex_shrink_0()
        .bg(if ext_pressed {
            pal.pressed_top_rim
        } else if ext_hovered {
            pal.hover_top_rim
        } else {
            pal.top_rim
        });

    let mut inner_face = div()
        .id((id_str.clone(), 2usize))
        .relative()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .bg(if ext_pressed {
            pal.pressed_face_bg
        } else if ext_hovered {
            pal.hover_face_bg
        } else {
            pal.face_bg
        })
        .border_l_1()
        .border_r_1()
        .border_color(if spec.disabled {
            theme.line_subtle
        } else if ext_hovered {
            pal.hover_side_border
        } else {
            pal.side_border
        })
        .when(ext_pressed, |el| el.pt(px(press_dy)))
        .flex()
        .items_center()
        .justify_center()
        .child(face_content);

    let bot_bar = div()
        .id((id_str.clone(), 3usize))
        .w_full()
        .h(px(1.0))
        .flex_shrink_0()
        .bg(pal.bottom_border);

    if !spec.disabled && !ext_pressed {
        let hover_top = pal.hover_top_rim;
        let pressed_top = pal.pressed_top_rim;
        let hover_bg = pal.hover_face_bg;
        let hover_side = pal.hover_side_border;
        let pressed_bg = pal.pressed_face_bg;

        top_bar = top_bar
            .group_hover(id_str.clone(), move |s| s.bg(hover_top))
            .group_active(id_str.clone(), move |s| s.bg(pressed_top));

        inner_face = inner_face
            .group_hover(id_str.clone(), move |s| {
                s.bg(hover_bg).border_color(hover_side)
            })
            .group_active(id_str.clone(), move |s| s.bg(pressed_bg).pt(px(press_dy)));
    }

    if spec.side_rivets {
        inner_face = inner_face.child(side_rivets_overlay(8.5, 4.0, *theme));
    }

    outer = outer.child(top_bar).child(inner_face).child(bot_bar);
    if let Some(ov) = overlay_child {
        outer = outer.child(ov);
    }
    outer.into_any_element()
}

// ============================================================================
// Scalloped Theater Plaque & Inline Expand Controls
// ============================================================================

/// Helper building an inverted-corner (concave scalloped) plaque path inside `(x0, y0, x1, y1)`.
fn build_scalloped_plaque_path(
    pb: &mut PathBuilder,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
) {
    let r = r.min((x1 - x0) * 0.25).min((y1 - y0) * 0.38).max(1.5);
    let steps = 5usize;
    let frac_pi_2 = std::f32::consts::FRAC_PI_2;
    let pi = std::f32::consts::PI;

    pb.move_to(point(px(x0 + r), px(y0)));
    pb.line_to(point(px(x1 - r), px(y0)));
    for s in 1..=steps {
        let th = pi - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x1 + r * th.cos()), px(y0 + r * th.sin())));
    }
    pb.line_to(point(px(x1), px(y1 - r)));
    for s in 1..=steps {
        let th = 1.5 * pi - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x1 + r * th.cos()), px(y1 + r * th.sin())));
    }
    pb.line_to(point(px(x0 + r), px(y1)));
    for s in 1..=steps {
        let th = 2.0 * pi - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x0 + r * th.cos()), px(y1 + r * th.sin())));
    }
    pb.line_to(point(px(x0), px(y0 + r)));
    for s in 1..=steps {
        let th = frac_pi_2 - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x0 + r * th.cos()), px(y0 + r * th.sin())));
    }
    pb.close();
}

/// Paints the Dota 2 Midway backstage theater plaque backed by Catfood 2.0 `FULCRUM_DOTA_DARK`
/// tokens: inverted concave corner notches, crisp 1px specular top highlight rim, antique-brass
/// hairline border, and subtle left/right domed bronze rivets.
pub fn scalloped_theater_plaque_bg(
    active: bool,
    with_rivets: bool,
    theme: PanoramaTheme,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x) + 0.5;
            let y0 = f32::from(bounds.origin.y) + 0.5;
            let x1 = f32::from(bounds.origin.x + bounds.size.width) - 0.5;
            let y1 = f32::from(bounds.origin.y + bounds.size.height) - 0.5;
            let w = x1 - x0;
            let h = y1 - y0;
            if w < 12.0 || h < 10.0 {
                return;
            }
            let ca = theme.alphas.card_alpha;
            let ba = theme.alphas.border_alpha;
            let p = &theme.catfood.palette;
            let notch_r = (h * 0.14).clamp(2.8, 4.2);

            // 1. Subtle drop shadow under plaque
            let mut sh_pb = PathBuilder::fill();
            build_scalloped_plaque_path(&mut sh_pb, x0, y0 + 1.0, x1, y1 + 1.0, notch_r);
            if let Ok(path) = sh_pb.build() {
                window.paint_path(path, rgba_scaled(0x0402079A, ca));
            }

            // 2. Main scalloped plaque fill
            let fill_col = if active {
                linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3F2E28, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 1.0),
                )
            } else {
                linear_gradient(
                    180.0,
                    linear_color_stop(token_hsla(p.bg_surface_2, ca), 0.0),
                    linear_color_stop(token_hsla(p.bg_surface_1, ca), 1.0),
                )
            };
            let mut fill_pb = PathBuilder::fill();
            build_scalloped_plaque_path(&mut fill_pb, x0, y0, x1, y1, notch_r);
            if let Ok(path) = fill_pb.build() {
                window.paint_path(path, fill_col);
            }

            // 3. Catfood 2.0 1px optical specular top rim along top edge
            if theme.catfood.material.uses_specular_top_rim {
                let rim_col = if active {
                    token_hsla(p.specular_hover, ba)
                } else {
                    token_hsla(p.specular_top, ba)
                };
                window.paint_quad(gpui::fill(
                    gpui::Bounds::new(
                        point(px(x0 + notch_r + 1.0), px(y0 + 0.8)),
                        gpui::size(px((w - (notch_r + 1.0) * 2.0).max(0.0)), px(1.0)),
                    ),
                    rim_col,
                ));
            }

            // 4. Outer antique-brass hairline stroke
            let outer_col = if active {
                token_hsla(p.line_default, ba)
            } else {
                token_hsla(p.line_subtle, ba)
            };
            let mut outer_pb = PathBuilder::stroke(px(1.0));
            build_scalloped_plaque_path(&mut outer_pb, x0, y0, x1, y1, notch_r);
            if let Ok(path) = outer_pb.build() {
                window.paint_path(path, outer_col);
            }

            // 5. Inner delicate double-line antique-copper inlay
            if w > 18.0 && h > 14.0 {
                let inset = 2.5;
                let inner_col = if active {
                    token_hsla(p.line_subtle, ba * 0.85)
                } else {
                    hex_alpha(0x3F3024, ba * 0.65)
                };
                let mut inner_pb = PathBuilder::stroke(px(0.75));
                build_scalloped_plaque_path(
                    &mut inner_pb,
                    x0 + inset,
                    y0 + inset,
                    x1 - inset,
                    y1 - inset,
                    (notch_r - 1.2).max(1.5),
                );
                if let Ok(path) = inner_pb.build() {
                    window.paint_path(path, inner_col);
                }
            }

            // 6. Paired delicate left/right bronze dome rivets
            if with_rivets && w > 48.0 {
                let cy = y0 + h * 0.5;
                paint_domed_rivet(window, x0 + 9.0, cy, 3.4, &theme);
                paint_domed_rivet(window, x1 - 9.0, cy, 3.4, &theme);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Interactive scalloped antique-brass theater plaque control (Midway archetype plaques & section bars).
#[allow(clippy::too_many_arguments)]
pub fn theater_plaque_control<F>(
    id: impl Into<SharedString>,
    height: Pixels,
    active: bool,
    with_rivets: bool,
    flex_grow: bool,
    theme: &PanoramaTheme,
    content: AnyElement,
    on_click: Option<F>,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let p = &theme.catfood.palette;
    let hover_wash = linear_gradient(
        180.0,
        linear_color_stop(token_hsla(p.bg_hover, theme.alphas.card_alpha), 0.0),
        linear_color_stop(rgba_scaled(0xE6BA640E, theme.alphas.card_alpha), 1.0),
    );
    let press_wash = rgba_scaled(0x0A060E52, theme.alphas.card_alpha);
    let hover_rim = theme.specular_hover;
    let press_rim = theme.specular_pressed;
    let hover_shadow = shadow_specs_to_gpui(p.glow_soft, theme.alphas.border_alpha * 0.65);
    let press_shadow = theme.pressed_pit_shadow();
    let press_dy = theme.catfood.material.press_translate_y_px;

    let mut outer = div()
        .id(ElementId::Name(id_str.clone()))
        .group(id_str.clone())
        .relative()
        .h(height)
        .rounded(px(2.0))
        .flex()
        .items_center()
        .justify_center()
        .child(scalloped_theater_plaque_bg(active, with_rivets, *theme))
        .child(
            div()
                .id((id_str.clone(), 1usize))
                .relative()
                .w_full()
                .h_full()
                .border_t_1()
                .border_color(rgba(0x00000000))
                .flex()
                .items_center()
                .justify_center()
                .when(!theme.click_through, |el| {
                    el.group_hover(id_str.clone(), move |s| {
                        s.bg(hover_wash).border_color(hover_rim)
                    })
                    .group_active(id_str.clone(), move |s| {
                        s.bg(press_wash).border_color(press_rim).pt(px(press_dy))
                    })
                })
                .child(content),
        );

    if flex_grow {
        outer = outer.flex_1().min_w(px(0.0));
    } else {
        outer = outer.w_full().flex_shrink_0();
    }
    if theme.click_through {
        outer = outer.cursor(CursorStyle::Arrow);
    } else {
        outer = outer
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.shadow(hover_shadow.clone()))
            .active(move |s| s.shadow(press_shadow.clone()));
        if let Some(cb) = on_click {
            outer = outer.on_click(cb);
        }
    }
    outer.into_any_element()
}

/// Borderless inline list expand/collapse slot (`flex_1`, `24.0 DIP` height) for single-slot
/// or dual-slot bottom drawers inside a recessed dark-wood or slate well.
pub fn panorama_inline_expand_slot<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    expanded: bool,
    theme: &PanoramaTheme,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let id_str: SharedString = id.into();
    let label_str: SharedString = label.into();
    let press_dy = theme.catfood.material.press_translate_y_px;
    let hover_bg = if theme.is_draft_slate() {
        linear_gradient(
            180.0,
            linear_color_stop(rgba_scaled(0x283A4E7A, theme.alphas.card_alpha), 0.0),
            linear_color_stop(rgba_scaled(0x18253466, theme.alphas.card_alpha), 1.0),
        )
    } else {
        linear_gradient(
            180.0,
            linear_color_stop(rgba_scaled(0x4A362C78, theme.alphas.card_alpha), 0.0),
            linear_color_stop(rgba_scaled(0x2B1E1F64, theme.alphas.card_alpha), 1.0),
        )
    };
    let press_bg = if theme.is_draft_slate() {
        rgba_scaled(0x0B131DB8, theme.alphas.card_alpha)
    } else {
        rgba_scaled(0x160E12BC, theme.alphas.card_alpha)
    };
    let hover_border = theme.specular_hover;
    let hover_shadow = vec![BoxShadow {
        color: if theme.is_draft_slate() {
            rgba_scaled(0x6C8FB330, theme.alphas.border_alpha)
        } else {
            token_hsla(theme.catfood.palette.accent_hover.with_alpha(0.24), theme.alphas.border_alpha)
        },
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(4.0),
        spread_radius: px(0.0),
        inset: true,
    }];
    let press_shadow = theme.pressed_pit_shadow();

    let mut slot = div()
        .id(ElementId::Name(id_str))
        .flex_1()
        .min_w(px(0.0))
        .h(px(24.0))
        .px(px(6.0))
        .border_t_1()
        .border_color(rgba(0x00000000))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .child(
            div()
                .font_family(crate::platform::gpui_theme::FONT_UI)
                .font_features(crate::platform::gpui_theme::tnum_features())
                .text_size(px(10.5))
                .line_height(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(if expanded {
                    theme.text_sand
                } else {
                    theme.accent_gold_crown
                })
                .truncate()
                .child(label_str),
        )
        .child(fold_chevron_icon(
            8.5,
            8.5,
            expanded,
            if expanded {
                theme.text_ash
            } else {
                theme.accent_gold_rim
            },
        ));

    if theme.click_through {
        slot = slot.cursor(CursorStyle::Arrow);
    } else {
        slot = slot
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| {
                s.bg(hover_bg)
                    .border_color(hover_border)
                    .shadow(hover_shadow.clone())
            })
            .active(move |s| {
                s.bg(press_bg)
                    .border_color(rgba(0x00000000))
                    .shadow(press_shadow.clone())
                    .pt(px(press_dy))
            })
            .on_click(on_click);
    }
    slot.into_any_element()
}

/// Full-width single-slot inline expand/collapse control (`24.0 DIP`) anchored inside a recessed well.
pub fn panorama_inline_expand_row<F>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    expanded: bool,
    theme: &PanoramaTheme,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .w_full()
        .h(px(24.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .child(panorama_inline_expand_slot(
            id, label, expanded, theme, on_click,
        ))
        .into_any_element()
}
