//! Unified Panorama mechanical bevel controls & crisp GPUI `canvas` vector artwork:
//! - `panorama_bevel_control` / `panorama_bevel_control_ext`: strict optical centering (`top_bar +
//!   flex_1 lit face + bot_bar`, zero `.pt(px(1.0))` skew, zero embedded bottom gauge bars),
//!   native release-inside-hitbox click semantics, and `SurfaceAlphaProfile`-scaled surfaces.
//! - `panorama_armor_shell`: transparent outer frame -> `OUTER_MOLDING_DIP = 2.0` -> alpha-scaled
//!   dark-timber plank stage (`wood_stage_backdrop`) -> forged 3-layer brass molding & corner
//!   brackets (`outer_shell_molding_overlay`). ZERO opaque solid black fallback backplates!
//! - Ref-08 3D domed circular rivets (`paint_domed_rivet`, `side_rivets_overlay`,
//!   `top_corner_rivets_overlay`), Dota 2 double-stacked gold coins, orthogonal recipe tree
//!   connectors, focus pointer bridge, and crisp topbar/chrome vector icons.

#![allow(dead_code)]

use std::sync::Arc;

use gpui::{
    canvas, div, fill, img, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px,
    rgb, rgba, size, AnyElement, App, Background, Bounds, BoxShadow, ClickEvent, CursorStyle,
    ElementId, Hsla, Image, InteractiveElement, IntoElement, ObjectFit, ParentElement, PathBuilder,
    Pixels, Point, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    Window,
};

use crate::platform::gpui_theme::{
    hex_alpha, rgba_scaled, PanoramaTheme, OUTER_MOLDING_DIP,
};

// ============================================================================
// Unified Release-Triggered Bevel Control Primitive
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BevelTone {
    /// Standard dark iron Panorama bevel button (`#211B29 -> #15111C`).
    DarkIron,
    /// Quiet charcoal-slate plaque for all unselected archetypes (`#2A2333 -> #1B1622`).
    DarkSlate,
    /// Warm dark bronze folding bar (`#332722 -> #201816`).
    DarkBronzeBar,
    /// Riveted warm weathered bronze active plaque (`#564435 -> #362A20`).
    RivetedBronzeActive,
    /// Crimson velvet + 2px luminous gold crown active mode plaque (`#54202C -> #2D1018`).
    CrimsonVelvetGold,
    /// Warm lit buyable-gold face strictly for affordable parts & available updates (`#41331F -> #241C14`).
    BuyableGold,
    /// Deep matte emerald recessed face for owned components (`#112118 -> #0A140F`).
    OwnedEmerald,
    /// Dark iron at rest transitioning to crimson border & fill on hover (Close / Reset).
    Danger,
    /// Permanently crimson-tinted danger/alert surface (`#4A1C22 -> #2B0F14`).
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

struct BevelPalette {
    face_bg: Background,
    top_edge: Hsla,
    side_edge: Hsla,
    bottom_bevel: Hsla,
    hover_face_bg: Background,
    hover_top_edge: Hsla,
    hover_side_edge: Hsla,
    pressed_face_bg: Background,
    pressed_top_groove: Hsla,
    top_border_px: f32,
    bottom_border_px: f32,
}

fn tone_palette(
    tone: BevelTone,
    active: bool,
    luminous_gold_rim: bool,
    theme: &PanoramaTheme,
) -> BevelPalette {
    let ca = theme.alphas.card_alpha;
    let ba = theme.alphas.border_alpha;
    let pressed_groove = rgba_scaled(0x05070AE0, ba);

    let mut pal = if theme.is_draft_slate() {
        // Dota 2 Panorama Cold Obsidian & Brushed Steel-Slate palette (ZERO wood/brown/velvet)
        match tone {
            BevelTone::CrimsonVelvetGold => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x212F3E, ca), 0.0),
                    linear_color_stop(hex_alpha(0x131C26, ca), 1.0),
                ),
                top_edge: hex_alpha(0xC9A45C, ba),
                side_edge: hex_alpha(0x3B4E62, ba),
                bottom_bevel: hex_alpha(0x090D12, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2B3D50, ca), 0.0),
                    linear_color_stop(hex_alpha(0x192533, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xDFBA68, ba),
                hover_side_edge: hex_alpha(0x4E667E, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x18232E, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0E151D, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 2.0,
                bottom_border_px: 1.0,
            },
            BevelTone::RivetedBronzeActive => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x243342, ca), 0.0),
                    linear_color_stop(hex_alpha(0x16202B, ca), 1.0),
                ),
                top_edge: if active {
                    hex_alpha(0xC9A45C, ba)
                } else {
                    hex_alpha(0x4A5E72, ba)
                },
                side_edge: hex_alpha(0x364758, ba),
                bottom_bevel: hex_alpha(0x090D12, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2D4052, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1C2936, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xDFBA68, ba),
                hover_side_edge: hex_alpha(0x526A82, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1B2632, ca), 0.0),
                    linear_color_stop(hex_alpha(0x101720, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DarkBronzeBar => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1B2530, ca), 0.0),
                    linear_color_stop(hex_alpha(0x11171F, ca), 1.0),
                ),
                top_edge: hex_alpha(0x3E4F61, ba),
                side_edge: hex_alpha(0x283440, ba),
                bottom_bevel: hex_alpha(0x080B0F, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x23303E, ca), 0.0),
                    linear_color_stop(hex_alpha(0x17202B, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0x586E85, ba),
                hover_side_edge: hex_alpha(0x394A5C, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x141C24, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0C1117, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::BuyableGold => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2E2A1F, ca), 0.0),
                    linear_color_stop(hex_alpha(0x191815, ca), 1.0),
                ),
                top_edge: hex_alpha(0xDFBA68, ba),
                side_edge: hex_alpha(0x9E8148, ba),
                bottom_bevel: hex_alpha(0x100E0A, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3B3424, ca), 0.0),
                    linear_color_stop(hex_alpha(0x221F19, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xF0CC7A, ba),
                hover_side_edge: hex_alpha(0xB89856, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x231F16, ca), 0.0),
                    linear_color_stop(hex_alpha(0x14120E, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::OwnedEmerald => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x122A21, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0A1713, ca), 1.0),
                ),
                top_edge: hex_alpha(0x2ECC71, ba),
                side_edge: hex_alpha(0x22784A, ba),
                bottom_bevel: hex_alpha(0x060E0B, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x18382B, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0E211A, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0x4EE68F, ba),
                hover_side_edge: hex_alpha(0x2E9B60, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x0E2019, ca), 0.0),
                    linear_color_stop(hex_alpha(0x08120F, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::Danger => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x19212A, ca), 0.0),
                    linear_color_stop(hex_alpha(0x10161D, ca), 1.0),
                ),
                top_edge: hex_alpha(0x364454, ba),
                side_edge: hex_alpha(0x26313D, ba),
                bottom_bevel: hex_alpha(0x070B0F, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x521F24, ca), 0.0),
                    linear_color_stop(hex_alpha(0x321015, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xE04838, ba),
                hover_side_edge: hex_alpha(0x9E302A, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3D1519, ca), 0.0),
                    linear_color_stop(hex_alpha(0x240B0E, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DangerCrimson => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x40181C, ca), 0.0),
                    linear_color_stop(hex_alpha(0x240D11, ca), 1.0),
                ),
                top_edge: hex_alpha(0xE04838, ba),
                side_edge: hex_alpha(0x8C2A26, ba),
                bottom_bevel: hex_alpha(0x120608, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x542025, ca), 0.0),
                    linear_color_stop(hex_alpha(0x331217, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xF06050, ba),
                hover_side_edge: hex_alpha(0xB03832, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x331216, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1B090C, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DarkSlate => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1C2632, ca), 0.0),
                    linear_color_stop(hex_alpha(0x121922, ca), 1.0),
                ),
                top_edge: if active {
                    hex_alpha(0xC9A45C, ba)
                } else {
                    hex_alpha(0x3B4B5C, ba)
                },
                side_edge: if active {
                    hex_alpha(0x7E683E, ba)
                } else {
                    hex_alpha(0x283440, ba)
                },
                bottom_bevel: hex_alpha(0x070B0F, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x253242, ca), 0.0),
                    linear_color_stop(hex_alpha(0x18222E, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0x5A7088, ba),
                hover_side_edge: hex_alpha(0x3C4E60, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x151D26, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0D131A, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DarkIron => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x17202A, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0F151D, ca), 1.0),
                ),
                top_edge: if active {
                    hex_alpha(0xC9A45C, ba)
                } else {
                    hex_alpha(0x334150, ba)
                },
                side_edge: if active {
                    hex_alpha(0x7E683E, ba)
                } else {
                    hex_alpha(0x232E3A, ba)
                },
                bottom_bevel: hex_alpha(0x070B0F, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x212D3B, ca), 0.0),
                    linear_color_stop(hex_alpha(0x151E28, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0x526880, ba),
                hover_side_edge: hex_alpha(0x38495B, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x121922, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0B1016, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
        }
    } else {
        // Midway of Madness Backstage Theater palette (dark plum-walnut, crimson velvet, antique brass)
        match tone {
            BevelTone::CrimsonVelvetGold => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x501B28, ca), 0.0),
                    linear_color_stop(hex_alpha(0x2B0E16, ca), 1.0),
                ),
                top_edge: hex_alpha(0xE6BA64, ba),
                side_edge: hex_alpha(0x884B54, ba),
                bottom_bevel: hex_alpha(0x14070B, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x632232, ca), 0.0),
                    linear_color_stop(hex_alpha(0x38121D, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xF5CE7A, ba),
                hover_side_edge: hex_alpha(0xA65C64, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x401520, ca), 0.0),
                    linear_color_stop(hex_alpha(0x220B11, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 2.0,
                bottom_border_px: 1.0,
            },
            BevelTone::RivetedBronzeActive => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x4B392C, ca), 0.0),
                    linear_color_stop(hex_alpha(0x2C211B, ca), 1.0),
                ),
                top_edge: if active {
                    hex_alpha(0xCFA868, ba)
                } else {
                    hex_alpha(0xA48458, ba)
                },
                side_edge: hex_alpha(0x745A3D, ba),
                bottom_bevel: hex_alpha(0x120D0A, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x5C4636, ca), 0.0),
                    linear_color_stop(hex_alpha(0x382A21, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xF2C45A, ba),
                hover_side_edge: hex_alpha(0xB8935A, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3B2C22, ca), 0.0),
                    linear_color_stop(hex_alpha(0x231A15, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DarkBronzeBar => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2E2225, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1C1519, ca), 1.0),
                ),
                top_edge: hex_alpha(0x94754F, ba),
                side_edge: hex_alpha(0x5A442E, ba),
                bottom_bevel: hex_alpha(0x0D090B, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3D2D30, ca), 0.0),
                    linear_color_stop(hex_alpha(0x261C21, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xB8935A, ba),
                hover_side_edge: hex_alpha(0x7A6043, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x251B1E, ca), 0.0),
                    linear_color_stop(hex_alpha(0x161013, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::BuyableGold => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x41331F, ca), 0.0),
                    linear_color_stop(hex_alpha(0x241C14, ca), 1.0),
                ),
                top_edge: hex_alpha(0xE3B95E, ba),
                side_edge: hex_alpha(0xB88E3C, ba),
                bottom_bevel: hex_alpha(0x1A1308, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x524026, ca), 0.0),
                    linear_color_stop(hex_alpha(0x30251A, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xF6CF75, ba),
                hover_side_edge: hex_alpha(0xD8AA4E, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x342818, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1C150E, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::OwnedEmerald => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x112118, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0A140F, ca), 1.0),
                ),
                top_edge: hex_alpha(0x3D8A5A, ba),
                side_edge: hex_alpha(0x2B6743, ba),
                bottom_bevel: hex_alpha(0x060D09, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x172D20, ca), 0.0),
                    linear_color_stop(hex_alpha(0x0E1D15, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0x52C978, ba),
                hover_side_edge: hex_alpha(0x3C8A5B, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x0D1A12, ca), 0.0),
                    linear_color_stop(hex_alpha(0x08100C, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::Danger => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x221A26, ca), 0.0),
                    linear_color_stop(hex_alpha(0x140F19, ca), 1.0),
                ),
                top_edge: hex_alpha(0x46384B, ba),
                side_edge: hex_alpha(0x312636, ba),
                bottom_bevel: hex_alpha(0x0A070E, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x5C2229, ca), 0.0),
                    linear_color_stop(hex_alpha(0x3B1318, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xE04F4F, ba),
                hover_side_edge: hex_alpha(0xA63636, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x45171C, ca), 0.0),
                    linear_color_stop(hex_alpha(0x290D10, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DangerCrimson => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x4A1C22, ca), 0.0),
                    linear_color_stop(hex_alpha(0x2B0F14, ca), 1.0),
                ),
                top_edge: hex_alpha(0xC93B3B, ba),
                side_edge: hex_alpha(0x8C2A2A, ba),
                bottom_bevel: hex_alpha(0x140709, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x5E242C, ca), 0.0),
                    linear_color_stop(hex_alpha(0x3B151B, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xE85A5A, ba),
                hover_side_edge: hex_alpha(0xB53D3D, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3A1419, ca), 0.0),
                    linear_color_stop(hex_alpha(0x200A0D, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DarkSlate => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x251C2A, ca), 0.0),
                    linear_color_stop(hex_alpha(0x17111C, ca), 1.0),
                ),
                top_edge: if active {
                    hex_alpha(0x9E8056, ba)
                } else {
                    hex_alpha(0x473A4F, ba)
                },
                side_edge: if active {
                    hex_alpha(0x6B5439, ba)
                } else {
                    hex_alpha(0x312839, ba)
                },
                bottom_bevel: hex_alpha(0x0A070E, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x322639, ca), 0.0),
                    linear_color_stop(hex_alpha(0x201826, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xB8935A, ba),
                hover_side_edge: hex_alpha(0x7A6043, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1D1622, ca), 0.0),
                    linear_color_stop(hex_alpha(0x120E16, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
            BevelTone::DarkIron => BevelPalette {
                face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x1F1824, ca), 0.0),
                    linear_color_stop(hex_alpha(0x140F19, ca), 1.0),
                ),
                top_edge: if active {
                    hex_alpha(0x9E8056, ba)
                } else {
                    hex_alpha(0x42364A, ba)
                },
                side_edge: if active {
                    hex_alpha(0x6B5439, ba)
                } else {
                    hex_alpha(0x2D2434, ba)
                },
                bottom_bevel: hex_alpha(0x0A070E, ba),
                hover_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x2D2334, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1D1624, ca), 1.0),
                ),
                hover_top_edge: hex_alpha(0xB8935A, ba),
                hover_side_edge: hex_alpha(0x7A6043, ba),
                pressed_face_bg: linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x19131F, ca), 0.0),
                    linear_color_stop(hex_alpha(0x100C15, ca), 1.0),
                ),
                pressed_top_groove: pressed_groove,
                top_border_px: 1.0,
                bottom_border_px: 2.0,
            },
        }
    };

    if luminous_gold_rim {
        let gold = hex_alpha(0xF3C35A, 1.0);
        pal.top_edge = gold;
        pal.side_edge = gold;
        pal.hover_top_edge = hex_alpha(0xFFE08C, 1.0);
        pal.hover_side_edge = gold;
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

/// Unified Panorama mechanical bevel control (zero embedded bottom gauge bars, zero `.pt(px(1.0))`
/// skew: lit face uses `flex_1()` between `top_bar` and `bot_bar`, shifting cleanly `+1.0 DIP` on
/// press while keeping text optically centered inside the lit face with `<= 0.5 DIP` offset).
///
/// Triggers exclusively on mouse-up inside the same hitbox via GPUI stateful `on_click`.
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

    let top_px = if ext_pressed { 2.0 } else { pal.top_border_px };
    let bot_px = if ext_pressed { 1.0 } else { pal.bottom_border_px };

    let mut outer = div()
        .id(ElementId::Name(id_str.clone()))
        .group(id_str.clone())
        .relative()
        .h(spec.height)
        .rounded(px(1.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .bg(pal.bottom_bevel);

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
        let hover_glow_col = match spec.tone {
            BevelTone::Danger | BevelTone::DangerCrimson => {
                rgba_scaled(0xE04F4F52, theme.alphas.border_alpha)
            }
            BevelTone::OwnedEmerald => rgba_scaled(0x4EC97648, theme.alphas.border_alpha),
            BevelTone::BuyableGold | BevelTone::CrimsonVelvetGold => {
                rgba_scaled(0xF3C35A56, theme.alphas.border_alpha)
            }
            _ if theme.is_draft_slate() => {
                if spec.active {
                    rgba_scaled(0xDFBA6848, theme.alphas.border_alpha)
                } else {
                    rgba_scaled(0x7DA8D440, theme.alphas.border_alpha)
                }
            }
            _ => rgba_scaled(0xE8BC664C, theme.alphas.border_alpha),
        };
        let hover_shadow = vec![BoxShadow {
            color: hover_glow_col,
            offset: Point::new(px(0.0), px(0.0)),
            blur_radius: px(5.0),
            spread_radius: px(0.5),
            inset: false,
        }];
        let active_shadow = vec![BoxShadow {
            color: rgba_scaled(0x000000B0, theme.alphas.card_alpha),
            offset: Point::new(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: true,
        }];
        outer = outer
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| s.shadow(hover_shadow.clone()))
            .active(move |s| s.shadow(active_shadow.clone()));
        if ext_hovered {
            outer = outer.shadow(vec![BoxShadow {
                color: hover_glow_col,
                offset: Point::new(px(0.0), px(0.0)),
                blur_radius: px(5.0),
                spread_radius: px(0.5),
                inset: false,
            }]);
        }
        if let Some(cb) = on_click {
            outer = outer.on_click(cb);
        }
    }

    let mut top_bar = div()
        .id((id_str.clone(), 1usize))
        .w_full()
        .h(px(top_px))
        .flex_shrink_0()
        .bg(if ext_pressed {
            pal.pressed_top_groove
        } else if ext_hovered {
            pal.hover_top_edge
        } else {
            pal.top_edge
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
            hex_alpha(0x2B2533, theme.alphas.border_alpha)
        } else if ext_hovered {
            pal.hover_side_edge
        } else {
            pal.side_edge
        })
        .flex()
        .items_center()
        .justify_center()
        .child(face_content);

    let mut bot_bar = div()
        .id((id_str.clone(), 3usize))
        .w_full()
        .h(px(bot_px))
        .flex_shrink_0()
        .bg(pal.bottom_bevel);

    if !spec.disabled && !ext_pressed {
        let hover_top = pal.hover_top_edge;
        let pressed_top = pal.pressed_top_groove;
        let hover_bg = pal.hover_face_bg;
        let hover_side = pal.hover_side_edge;
        let pressed_bg = pal.pressed_face_bg;

        top_bar = top_bar
            .group_hover(id_str.clone(), move |s| s.bg(hover_top))
            .group_active(id_str.clone(), move |s| s.h(px(2.0)).bg(pressed_top));

        inner_face = inner_face
            .group_hover(id_str.clone(), move |s| {
                s.bg(hover_bg).border_color(hover_side)
            })
            .group_active(id_str.clone(), move |s| s.bg(pressed_bg));

        bot_bar = bot_bar.group_active(id_str.clone(), |s| s.h(px(1.0)));
    }

    if spec.side_rivets {
        inner_face = inner_face.child(side_rivets_overlay(8.5, 4.5, *theme));
    }

    outer = outer.child(top_bar).child(inner_face).child(bot_bar);
    if let Some(ov) = overlay_child {
        outer = outer.child(ov);
    }
    outer.into_any_element()
}

// ============================================================================
// Outer Panorama Shell & Ref-08 Dark-Timber Backdrop (Alpha-Linked)
// ============================================================================

/// Outer Panorama 3-layer tarnished brass frame + alpha-linked dark plum-walnut timber stage.
/// Strictly NEVER paints an opaque solid black backplate so `LightGlass`, `Translucent`, and
/// click-through transparency profiles compose cleanly through DirectComposition.
pub fn panorama_armor_shell(theme: &PanoramaTheme, content: AnyElement) -> AnyElement {
    let t = *theme;
    div()
        .relative()
        .size_full()
        .p(px(OUTER_MOLDING_DIP))
        .overflow_hidden()
        .child(
            div()
                .relative()
                .size_full()
                .bg(t.stage_gradient())
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(wood_stage_backdrop(t))
                .child(content),
        )
        .child(outer_shell_molding_overlay(t))
        .into_any_element()
}

/// Paints the mode-authentic stage backdrop (alpha-scaled by `bg_alpha`):
/// - `MidwayTheater`: deep plum-walnut backstage wainscoting with ultra-subtle (`< 3%` luma delta)
///   fine vertical wood silk grain (ZERO thick black container lines, ZERO giant elliptical knots),
///   top dark-crimson velvet curtain diffused glow (`#3A141E`), and soft theatrical edge vignette.
/// - `DraftSlate`: pure Dota 2 Panorama cold obsidian slate (`#0E1318 -> #090C10`) with diagonal
///   cool atmospheric mist wash and dark slate vignette (ZERO woodgrain, ZERO warm tones).
pub fn wood_stage_backdrop(theme: PanoramaTheme) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let bg_a = theme.alphas.bg_alpha;

            if theme.is_draft_slate() {
                // 1. Diagonal cool atmospheric mist wash from upper-left
                window.paint_quad(fill(
                    Bounds::new(point(px(x0), px(y0)), size(px(w), px(h * 0.65))),
                    linear_gradient(
                        145.0,
                        linear_color_stop(rgba_scaled(0x21354842, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x121D2800, bg_a), 1.0),
                    ),
                ));
                // 2. Subtle upper steel-blue top-edge ambient illumination
                window.paint_quad(fill(
                    Bounds::new(point(px(x0), px(y0)), size(px(w), px(h.min(180.0)))),
                    linear_gradient(
                        180.0,
                        linear_color_stop(rgba_scaled(0x2B425828, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x0E131800, bg_a), 1.0),
                    ),
                ));
                // 3. Soft cold obsidian vignette on left, right, and bottom edges
                let vig_w = (w * 0.16).min(56.0);
                window.paint_quad(fill(
                    Bounds::new(point(px(x0), px(y0)), size(px(vig_w), px(h))),
                    linear_gradient(
                        90.0,
                        linear_color_stop(rgba_scaled(0x04070B68, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x04070B00, bg_a), 1.0),
                    ),
                ));
                window.paint_quad(fill(
                    Bounds::new(point(px(x0 + w - vig_w), px(y0)), size(px(vig_w), px(h))),
                    linear_gradient(
                        90.0,
                        linear_color_stop(rgba_scaled(0x04070B00, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x04070B68, bg_a), 1.0),
                    ),
                ));
                let vig_b = (h * 0.22).min(110.0);
                window.paint_quad(fill(
                    Bounds::new(point(px(x0), px(y0 + h - vig_b)), size(px(w), px(vig_b))),
                    linear_gradient(
                        180.0,
                        linear_color_stop(rgba_scaled(0x04070B00, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x04070B62, bg_a), 1.0),
                    ),
                ));
                return;
            }

            // Midway of Madness Backstage Theater:
            // 1. Ultra-restrained fine organic vertical wood silk fibers (< 3% luma delta, zero harsh seams)
            let fiber_count = ((w / 22.0).round() as usize).clamp(4, 24);
            let segs = if h < 120.0 { 8_usize } else { 24_usize };
            for i in 0..fiber_count {
                let frac = (i as f32 + 0.5) / (fiber_count as f32);
                let base_x = x0 + w * frac;
                let seed = (i as f32) * 1.91 + 0.3;
                let is_light = i % 2 == 1;
                let col = if is_light { 0x2B203116 } else { 0x09060C1C };
                let mut pb = PathBuilder::stroke(px(0.95));
                let lo = x0 + 2.0;
                let hi = (x0 + w - 2.0).max(lo);
                for s in 0..=segs {
                    let t = s as f32 / segs as f32;
                    let gy = y0 + h * t;
                    let wave = (gy * 0.009 + seed).sin() * 2.4
                        + (gy * 0.021 + seed * 1.7).cos() * 0.9;
                    let gx = (base_x + wave).clamp(lo, hi);
                    let pt = point(px(gx), px(gy));
                    if s == 0 {
                        pb.move_to(pt);
                    } else {
                        pb.line_to(pt);
                    }
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgba_scaled(col, bg_a));
                }
            }

            // 2. Top dark-crimson velvet theater curtain diffused glow (#461624 -> #3A141E fading softly downward)
            let curtain_h = h.min(165.0);
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(curtain_h))),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgba_scaled(0x4A1725A8, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x3A141E00, bg_a), 1.0),
                ),
            ));
            // Subtle warm backstage velvet drape glow spanning full top hero banner width
            // (naturally framed by the soft horizontal edge vignettes below, zero vertical hard seam)
            let lamp_h = h.min(118.0);
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(lamp_h))),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgba_scaled(0x78243642, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x78243600, bg_a), 1.0),
                ),
            ));

            // 3. Soft theatrical plum-black vignette around left, right, and bottom edges
            let vig_w = (w * 0.15).min(48.0);
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(vig_w), px(h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(rgba_scaled(0x07040B78, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x07040B00, bg_a), 1.0),
                ),
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(x0 + w - vig_w), px(y0)), size(px(vig_w), px(h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(rgba_scaled(0x07040B00, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x07040B78, bg_a), 1.0),
                ),
            ));
            let vig_b = (h * 0.22).min(100.0);
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0 + h - vig_b)), size(px(w), px(vig_b))),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgba_scaled(0x06040900, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x0604096C, bg_a), 1.0),
                ),
            ));
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Paints a tactile 3D domed weathered-brass rivet (alpha-linked via `theme.alphas.border_alpha`).
pub fn paint_domed_rivet(
    window: &mut Window,
    cx: f32,
    cy: f32,
    diameter: f32,
    theme: &PanoramaTheme,
) {
    let r = diameter * 0.5;
    let ba = theme.alphas.border_alpha;

    // 1. Cast drop shadow down-right
    let sd = diameter + 0.8;
    let mut shadow = fill(
        Bounds::new(
            point(px(cx - sd * 0.5 + 0.45), px(cy - sd * 0.5 + 0.85)),
            size(px(sd), px(sd)),
        ),
        rgba_scaled(0x050304CC, ba),
    );
    shadow.corner_radii = (sd * 0.5).into();
    window.paint_quad(shadow);

    // 2. Dark recessed socket rim
    let rd = diameter + 0.8;
    let mut socket = fill(
        Bounds::new(point(px(cx - rd * 0.5), px(cy - rd * 0.5)), size(px(rd), px(rd))),
        theme.rivet_socket,
    );
    socket.corner_radii = (rd * 0.5).into();
    window.paint_quad(socket);

    // 3. Tarnished brass perimeter bevel
    let mut collar = fill(
        Bounds::new(point(px(cx - r), px(cy - r)), size(px(diameter), px(diameter))),
        theme.rivet_ring,
    );
    collar.corner_radii = r.into();
    window.paint_quad(collar);

    // 4. Directional domed metallic head
    let inner = (diameter - 0.9).max(1.5);
    let ir = inner * 0.5;
    let mut dome = fill(
        Bounds::new(point(px(cx - ir), px(cy - ir)), size(px(inner), px(inner))),
        linear_gradient(
            145.0,
            linear_color_stop(theme.rivet_core_hi, 0.0),
            linear_color_stop(theme.rivet_core_lo, 1.0),
        ),
    );
    dome.corner_radii = ir.into();
    window.paint_quad(dome);

    // 5. Upper-left specular glint
    let spec = (diameter * 0.34).max(1.0);
    let mut glint = fill(
        Bounds::new(
            point(px(cx - r * 0.42), px(cy - r * 0.44)),
            size(px(spec), px(spec)),
        ),
        theme.rivet_specular,
    );
    glint.corner_radii = (spec * 0.5).into();
    window.paint_quad(glint);
}

/// Paints Ref-08 paired 3D domed rivets vertically centered on the left & right flanks.
pub fn side_rivets_overlay(inset_x: f32, diameter: f32, theme: PanoramaTheme) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let cy = y0 + h * 0.5;
            paint_domed_rivet(window, x0 + inset_x, cy, diameter, &theme);
            paint_domed_rivet(window, x0 + w - inset_x, cy, diameter, &theme);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Paints paired 3D domed rivets on the top-left and top-right corners (e.g. Settings popover).
pub fn top_corner_rivets_overlay(
    inset_x: f32,
    inset_y: f32,
    diameter: f32,
    theme: PanoramaTheme,
) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            paint_domed_rivet(window, x0 + inset_x, y0 + inset_y, diameter, &theme);
            paint_domed_rivet(window, x0 + w - inset_x, y0 + inset_y, diameter, &theme);
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Paints the 3-layer forged outer shell molding (1px obsidian seal + 1px directional brass +
/// 1px inner recessed groove + 4 sturdy riveted corner brackets), alpha-scaled by `border_alpha`.
pub fn outer_shell_molding_overlay(theme: PanoramaTheme) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);

            // Layer 1: Outer 1px obsidian seal
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(1.0))),
                theme.frame_outer_seal,
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0 + h - 1.0)), size(px(w), px(1.0))),
                theme.frame_outer_seal,
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(1.0), px(h))),
                theme.frame_outer_seal,
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(x0 + w - 1.0), px(y0)), size(px(1.0), px(h))),
                theme.frame_outer_seal,
            ));

            // Layer 2: Directional tarnished brass frame at [1..w-1, 1..h-1]
            window.paint_quad(fill(
                Bounds::new(point(px(x0 + 1.0), px(y0 + 1.0)), size(px(w - 2.0), px(1.0))),
                theme.frame_brass_top,
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(x0 + 1.0), px(y0 + 2.0)), size(px(1.0), px(h - 4.0))),
                theme.frame_brass_side,
            ));
            window.paint_quad(fill(
                Bounds::new(
                    point(px(x0 + w - 2.0), px(y0 + 2.0)),
                    size(px(1.0), px(h - 4.0)),
                ),
                theme.frame_brass_side,
            ));
            window.paint_quad(fill(
                Bounds::new(
                    point(px(x0 + 1.0), px(y0 + h - 2.0)),
                    size(px(w - 2.0), px(1.0)),
                ),
                theme.frame_brass_bottom,
            ));

            // Layer 3: Inner 1px recessed iron groove at [2..w-2, 2..h-2]
            if w > 6.0 && h > 6.0 {
                window.paint_quad(fill(
                    Bounds::new(point(px(x0 + 2.0), px(y0 + 2.0)), size(px(w - 4.0), px(1.0))),
                    theme.frame_inner_groove,
                ));
                window.paint_quad(fill(
                    Bounds::new(
                        point(px(x0 + 2.0), px(y0 + h - 3.0)),
                        size(px(w - 4.0), px(1.0)),
                    ),
                    theme.frame_inner_groove,
                ));
                window.paint_quad(fill(
                    Bounds::new(point(px(x0 + 2.0), px(y0 + 2.0)), size(px(1.0), px(h - 4.0))),
                    theme.frame_inner_groove,
                ));
                window.paint_quad(fill(
                    Bounds::new(
                        point(px(x0 + w - 3.0), px(y0 + 2.0)),
                        size(px(1.0), px(h - 4.0)),
                    ),
                    theme.frame_inner_groove,
                ));
            }

            // 4 Forged Brass Corner Brackets (7x7 on compact strips, 8x8 on expanded/modals)
            let b_len = if h <= 42.0 { 6.0 } else { 7.0 };
            let rivet_d = if h <= 42.0 { 2.2 } else { 2.6 };
            let corners = [
                (x0 + 1.0, y0 + 1.0, true, true),
                (x0 + w - 1.0 - b_len, y0 + 1.0, false, true),
                (x0 + 1.0, y0 + h - 1.0 - b_len, true, false),
                (x0 + w - 1.0 - b_len, y0 + h - 1.0 - b_len, false, false),
            ];
            for (cx, cy, is_left, is_top) in corners {
                let hy = if is_top { cy } else { cy + b_len - 2.0 };
                window.paint_quad(fill(
                    Bounds::new(point(px(cx), px(hy)), size(px(b_len), px(2.0))),
                    if is_top {
                        theme.bracket_lit
                    } else {
                        theme.bracket_mid
                    },
                ));
                let vx = if is_left { cx } else { cx + b_len - 2.0 };
                window.paint_quad(fill(
                    Bounds::new(point(px(vx), px(cy)), size(px(2.0), px(b_len))),
                    theme.bracket_mid,
                ));
                let boss = 4.5_f32.min(b_len - 1.5);
                let bx = if is_left { cx } else { cx + b_len - boss };
                let by = if is_top { cy } else { cy + b_len - boss };
                window.paint_quad(fill(
                    Bounds::new(point(px(bx), px(by)), size(px(boss + 0.5), px(boss + 0.5))),
                    theme.bracket_shadow,
                ));
                window.paint_quad(fill(
                    Bounds::new(point(px(bx), px(by)), size(px(boss), px(boss))),
                    if is_top {
                        theme.bracket_lit
                    } else {
                        theme.bracket_mid
                    },
                ));
                paint_domed_rivet(window, bx + boss * 0.5, by + boss * 0.5, rivet_d, &theme);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

// ============================================================================
// Crisp Vector Icons & Tactical Artwork (Zero Emoji)
// ============================================================================

/// Authentic Dota 2 double-stacked metallic gold coins emblem (Ref 08).
pub fn double_gold_coins(width: f32, height: f32) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);

            let cw = w * 0.68;
            let ch = h * 0.72;
            let mut rear_shadow = fill(
                Bounds::new(point(px(x0), px(y0 + 0.5)), size(px(cw), px(ch))),
                rgb(0x6E4B14),
            );
            rear_shadow.corner_radii = (ch * 0.5).into();
            window.paint_quad(rear_shadow);

            let mut rear_face = fill(
                Bounds::new(
                    point(px(x0 + 0.6), px(y0 + 0.6)),
                    size(px(cw - 1.2), px(ch - 1.6)),
                ),
                rgb(0xD69D32),
            );
            rear_face.corner_radii = ((ch - 1.6) * 0.5).into();
            window.paint_quad(rear_face);

            let fx = x0 + w * 0.30;
            let fy = y0 + h * 0.24;
            let mut sep = fill(
                Bounds::new(
                    point(px(fx - 0.8), px(fy - 0.8)),
                    size(px(cw + 1.6), px(ch + 1.6)),
                ),
                rgba(0x0B0810D8),
            );
            sep.corner_radii = ((ch + 1.6) * 0.5).into();
            window.paint_quad(sep);

            let mut front_rim = fill(
                Bounds::new(point(px(fx), px(fy)), size(px(cw), px(ch))),
                rgb(0xA6721B),
            );
            front_rim.corner_radii = (ch * 0.5).into();
            window.paint_quad(front_rim);

            let mut front_face = fill(
                Bounds::new(
                    point(px(fx + 0.7), px(fy + 0.5)),
                    size(px(cw - 1.4), px(ch - 1.5)),
                ),
                linear_gradient(
                    160.0,
                    linear_color_stop(rgb(0xFCE083), 0.0),
                    linear_color_stop(rgb(0xDF9E2B), 1.0),
                ),
            );
            front_face.corner_radii = ((ch - 1.5) * 0.5).into();
            window.paint_quad(front_face);

            let mut shine = fill(
                Bounds::new(
                    point(px(fx + cw * 0.24), px(fy + ch * 0.20)),
                    size(px(cw * 0.42), px(ch * 0.28)),
                ),
                rgba(0xFFF6D2C0),
            );
            shine.corner_radii = (ch * 0.14).into();
            window.paint_quad(shine);
        },
    )
    .w(px(width))
    .h(px(height))
    .flex_shrink_0()
    .into_any_element()
}

/// Crisp 5-pointed star icon.
pub fn star_icon(size_px: f32, filled: bool, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.52;
            let r_outer = size_px * 0.48;
            let r_inner = r_outer * 0.42;

            let mut pts: Vec<Point<Pixels>> = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { r_outer } else { r_inner };
                pts.push(point(px(cx + r * angle.cos()), px(cy + r * angle.sin())));
            }

            let mut pb = if filled {
                PathBuilder::fill()
            } else {
                PathBuilder::stroke(px(1.1))
            };
            pb.add_polygon(&pts, true);
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

#[derive(Clone, Copy, Debug)]
pub enum ChevronDir {
    Up,
    Down,
    Left,
    Right,
}

/// Solid small caret (dropdown buttons, skill separators, action row right arrows).
pub fn chevron_icon(w_px: f32, h_px: f32, dir: ChevronDir, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;

            let pts = match dir {
                ChevronDir::Up => vec![
                    point(px(cx - 2.9), px(cy + 1.5)),
                    point(px(cx + 2.9), px(cy + 1.5)),
                    point(px(cx), px(cy - 1.9)),
                ],
                ChevronDir::Down => vec![
                    point(px(cx - 2.9), px(cy - 1.3)),
                    point(px(cx + 2.9), px(cy - 1.3)),
                    point(px(cx), px(cy + 2.1)),
                ],
                ChevronDir::Left => vec![
                    point(px(cx + 1.5), px(cy - 2.5)),
                    point(px(cx - 1.9), px(cy)),
                    point(px(cx + 1.5), px(cy + 2.5)),
                ],
                ChevronDir::Right => vec![
                    point(px(cx - 1.3), px(cy - 2.4)),
                    point(px(cx + 1.9), px(cy)),
                    point(px(cx - 1.3), px(cy + 2.4)),
                ],
            };
            let mut pb = PathBuilder::fill();
            pb.add_polygon(&pts, true);
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(w_px))
    .h(px(h_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Crisp open V-stroke chevron strictly for expandable accordion headers & kit rows.
pub fn fold_chevron_icon(w_px: f32, h_px: f32, expanded: bool, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let mut pb = PathBuilder::stroke(px(1.35));
            if expanded {
                pb.move_to(point(px(cx - 3.2), px(cy + 1.6)));
                pb.line_to(point(px(cx), px(cy - 1.7)));
                pb.line_to(point(px(cx + 3.2), px(cy + 1.6)));
            } else {
                pb.move_to(point(px(cx - 3.2), px(cy - 1.5)));
                pb.line_to(point(px(cx), px(cy + 1.8)));
                pb.line_to(point(px(cx + 3.2), px(cy - 1.5)));
            }
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(w_px))
    .h(px(h_px))
    .flex_shrink_0()
    .into_any_element()
}

pub fn diamond_emblem(size_px: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = size_px * 0.46;
            let pts = [
                point(px(cx), px(cy - r)),
                point(px(cx + r), px(cy)),
                point(px(cx), px(cy + r)),
                point(px(cx - r), px(cy)),
            ];
            let mut pb = PathBuilder::fill();
            pb.add_polygon(&pts, true);
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Hollow or solid diamond mark for Augment star indicator (`◆` / `◇`).
pub fn diamond_mark(size_px: f32, filled: bool, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = size_px * 0.44;
            let pts = [
                point(px(cx), px(cy - r)),
                point(px(cx + r), px(cy)),
                point(px(cx), px(cy + r)),
                point(px(cx - r), px(cy)),
            ];
            let mut pb = if filled {
                PathBuilder::fill()
            } else {
                PathBuilder::stroke(px(1.15))
            };
            pb.add_polygon(&pts, true);
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Crisp vector checkmark `✓`.
pub fn checkmark_icon(size_px: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);

            let mut pb = PathBuilder::stroke(px(1.65));
            pb.move_to(point(px(x0 + w * 0.16), px(y0 + h * 0.52)));
            pb.line_to(point(px(x0 + w * 0.42), px(y0 + h * 0.78)));
            pb.line_to(point(px(x0 + w * 0.86), px(y0 + h * 0.24)));
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Crisp vector clipboard copy icon (two overlapping document sheets).
pub fn copy_icon(size_px: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);

            // Front sheet outline
            let mut front = PathBuilder::stroke(px(1.25));
            front.move_to(point(px(x0 + w * 0.36), px(y0 + h * 0.34)));
            front.line_to(point(px(x0 + w * 0.84), px(y0 + h * 0.34)));
            front.line_to(point(px(x0 + w * 0.84), px(y0 + h * 0.86)));
            front.line_to(point(px(x0 + w * 0.36), px(y0 + h * 0.86)));
            front.line_to(point(px(x0 + w * 0.36), px(y0 + h * 0.34)));
            if let Ok(path) = front.build() {
                window.paint_path(path, color);
            }

            // Rear sheet L-bracket
            let mut rear = PathBuilder::stroke(px(1.25));
            rear.move_to(point(px(x0 + w * 0.22), px(y0 + h * 0.66)));
            rear.line_to(point(px(x0 + w * 0.16), px(y0 + h * 0.66)));
            rear.line_to(point(px(x0 + w * 0.16), px(y0 + h * 0.16)));
            rear.line_to(point(px(x0 + w * 0.66), px(y0 + h * 0.16)));
            rear.line_to(point(px(x0 + w * 0.66), px(y0 + h * 0.24)));
            if let Ok(path) = rear.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Crisp vector empty ban slot glyph (`⊘` circle + diagonal bar).
pub fn ban_empty_icon(size_px: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = size_px * 0.38;

            let mut ring = Vec::with_capacity(16);
            for i in 0..16 {
                let a = (i as f32) * std::f32::consts::TAU / 16.0;
                ring.push(point(px(cx + r * a.cos()), px(cy + r * a.sin())));
            }
            let mut circle = PathBuilder::stroke(px(1.15));
            circle.add_polygon(&ring, true);
            if let Ok(path) = circle.build() {
                window.paint_path(path, color);
            }

            let d = r * 0.72;
            let mut slash = PathBuilder::stroke(px(1.2));
            slash.move_to(point(px(cx - d), px(cy - d)));
            slash.line_to(point(px(cx + d), px(cy + d)));
            if let Ok(path) = slash.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Dota 2 native Panorama banned portrait overlay:
/// dimmed cool dark veil (preserving full hero facial legibility — ZERO red tape across face),
/// subtle bottom dark-crimson hairline, and a crisp tiny bottom-right `⊘` ban badge.
pub fn ban_diagonal_slash_overlay(theme: PanoramaTheme) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let ca = theme.alphas.card_alpha;
            let ba = theme.alphas.border_alpha;

            // 1. Subtle cool-dark dimming/desaturation veil (face remains clearly recognizable)
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(h))),
                rgba_scaled(0x070B118A, ca),
            ));

            // 2. Bottom dark-crimson ban indicator hairline (1.5px)
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0 + h - 1.5)), size(px(w), px(1.5))),
                hex_alpha(0xB53832, ba),
            ));

            // 3. Subtle miniature ban glyph tucked in bottom-right corner
            let r = 2.6_f32.min(h * 0.24);
            let cx = x0 + w - r - 1.8;
            let cy = y0 + h - r - 2.3;
            let mut bg_dot = fill(
                Bounds::new(point(px(cx - r), px(cy - r)), size(px(r * 2.0), px(r * 2.0))),
                rgba_scaled(0x14080AE4, ca),
            );
            bg_dot.corner_radii = r.into();
            window.paint_quad(bg_dot);

            let segs = 12usize;
            let mut ring = PathBuilder::stroke(px(0.9));
            for s in 0..=segs {
                let a = (s as f32 / segs as f32) * std::f32::consts::TAU;
                let pt = point(px(cx + (r - 0.5) * a.cos()), px(cy + (r - 0.5) * a.sin()));
                if s == 0 {
                    ring.move_to(pt);
                } else {
                    ring.line_to(pt);
                }
            }
            if let Ok(path) = ring.build() {
                window.paint_path(path, hex_alpha(0xD8483D, ba));
            }
            let d = (r - 0.8) * 0.68;
            let mut sl = PathBuilder::stroke(px(0.9));
            sl.move_to(point(px(cx - d), px(cy - d)));
            sl.line_to(point(px(cx + d), px(cy + d)));
            if let Ok(path) = sl.build() {
                window.paint_path(path, hex_alpha(0xD8483D, ba));
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Stage shield / round crest emblem beside `R{round}`.
pub fn stage_shield_icon(w_px: f32, h_px: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let pts = [
                point(px(x0 + w * 0.5), px(y0 + 0.5)),
                point(px(x0 + w - 1.0), px(y0 + h * 0.24)),
                point(px(x0 + w * 0.84), px(y0 + h * 0.72)),
                point(px(x0 + w * 0.5), px(y0 + h - 0.5)),
                point(px(x0 + w * 0.16), px(y0 + h * 0.72)),
                point(px(x0 + 1.0), px(y0 + h * 0.24)),
            ];
            let mut outer = PathBuilder::stroke(px(1.2));
            outer.add_polygon(&pts, true);
            if let Ok(path) = outer.build() {
                window.paint_path(path, color);
            }
            let cx = x0 + w * 0.5;
            let cy = y0 + h * 0.48;
            let inner_pts = [
                point(px(cx), px(cy - 2.3)),
                point(px(cx + 2.1), px(cy)),
                point(px(cx), px(cy + 2.3)),
                point(px(cx - 2.1), px(cy)),
            ];
            let mut inner = PathBuilder::fill();
            inner.add_polygon(&inner_pts, true);
            if let Ok(path) = inner.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(w_px))
    .h(px(h_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Crisp gear icon (`⚙`) for Topbar Settings button.
pub fn gear_icon(size_px: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r_outer = size_px * 0.42;
            let r_ring = size_px * 0.29;

            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let mut pb = PathBuilder::stroke(px(1.6));
                pb.move_to(point(
                    px(cx + r_ring * 0.85 * a.cos()),
                    px(cy + r_ring * 0.85 * a.sin()),
                ));
                pb.line_to(point(
                    px(cx + r_outer * a.cos()),
                    px(cy + r_outer * a.sin()),
                ));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }
            }
            let mut ring_pts = Vec::with_capacity(16);
            for i in 0..16 {
                let a = (i as f32) * std::f32::consts::TAU / 16.0;
                ring_pts.push(point(
                    px(cx + r_ring * a.cos()),
                    px(cy + r_ring * a.sin()),
                ));
            }
            let mut pb = PathBuilder::stroke(px(1.5));
            pb.add_polygon(&ring_pts, true);
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

/// Authentic Ref-08 twin opposing circular refresh/cycle arrows with tangent arrowheads.
pub fn cycle_arrow_icon(size_px: f32, clockwise: bool, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
            let cy = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
            let r = size_px * 0.34;
            let head_len = (size_px * 0.28).max(2.8);
            let head_half_w = (size_px * 0.20).max(2.1);

            let arcs: &[(f32, f32)] = if clockwise {
                &[(-155.0, 125.0), (25.0, 125.0)]
            } else {
                &[(-25.0, -125.0), (155.0, -125.0)]
            };

            for &(start_deg, span_deg) in arcs {
                let mut pb = PathBuilder::stroke(px(1.35));
                let steps = 10;
                for i in 0..=steps {
                    let deg = start_deg + span_deg * (i as f32 / steps as f32);
                    let rad = deg.to_radians();
                    let pt = point(px(cx + r * rad.cos()), px(cy + r * rad.sin()));
                    if i == 0 {
                        pb.move_to(pt);
                    } else {
                        pb.line_to(pt);
                    }
                }
                if let Ok(path) = pb.build() {
                    window.paint_path(path, color);
                }

                let end_rad = (start_deg + span_deg).to_radians();
                let ex = cx + r * end_rad.cos();
                let ey = cy + r * end_rad.sin();
                let dir_sign = if span_deg >= 0.0 { 1.0 } else { -1.0 };
                let tx = -end_rad.sin() * dir_sign;
                let ty = end_rad.cos() * dir_sign;
                let nx = end_rad.cos();
                let ny = end_rad.sin();

                let tip = point(
                    px(ex + tx * (head_len * 0.55)),
                    px(ey + ty * (head_len * 0.55)),
                );
                let wing_out = point(
                    px(ex - tx * (head_len * 0.45) + nx * head_half_w),
                    px(ey - ty * (head_len * 0.45) + ny * head_half_w),
                );
                let wing_in = point(
                    px(ex - tx * (head_len * 0.45) - nx * head_half_w),
                    px(ey - ty * (head_len * 0.45) - ny * head_half_w),
                );
                let mut arrow = PathBuilder::fill();
                arrow.add_polygon(&[tip, wing_out, wing_in], true);
                if let Ok(path) = arrow.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .w(px(size_px))
    .h(px(size_px))
    .flex_shrink_0()
    .into_any_element()
}

#[derive(Clone, Copy, Debug)]
pub enum TopbarIcon {
    ClickThrough,
    PinTop,
    Settings,
    Collapse,
    Expand,
    Close,
    ExternalLink,
    Search,
}

pub fn topbar_icon(kind: TopbarIcon, color: Hsla) -> AnyElement {
    match kind {
        TopbarIcon::Settings => gear_icon(12.0, color),
        _ => canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let x0 = f32::from(bounds.origin.x);
                let y0 = f32::from(bounds.origin.y);
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let cx = x0 + w * 0.5;
                let cy = y0 + h * 0.5;

                match kind {
                    TopbarIcon::ClickThrough => {
                        let arrow = [
                            point(px(cx - 3.6), px(cy - 4.6)),
                            point(px(cx - 3.6), px(cy + 3.8)),
                            point(px(cx - 1.1), px(cy + 1.6)),
                            point(px(cx + 0.9), px(cy + 4.9)),
                            point(px(cx + 2.4), px(cy + 4.1)),
                            point(px(cx + 0.4), px(cy + 0.8)),
                            point(px(cx + 3.6), px(cy + 0.5)),
                        ];
                        let mut cur = PathBuilder::fill();
                        cur.add_polygon(&arrow, true);
                        if let Ok(path) = cur.build() {
                            window.paint_path(path, color);
                        }
                        let mut ray = PathBuilder::stroke(px(1.15));
                        ray.move_to(point(px(cx + 1.6), px(cy - 4.6)));
                        ray.line_to(point(px(cx + 4.4), px(cy - 4.6)));
                        ray.line_to(point(px(cx + 4.4), px(cy - 1.8)));
                        if let Ok(path) = ray.build() {
                            window.paint_path(path, color.opacity(0.65));
                        }
                    }
                    TopbarIcon::PinTop => {
                        let cap = [
                            point(px(cx - 3.6), px(cy - 4.6)),
                            point(px(cx + 3.6), px(cy - 4.6)),
                            point(px(cx + 2.4), px(cy - 2.6)),
                            point(px(cx + 2.4), px(cy + 0.2)),
                            point(px(cx + 4.2), px(cy + 1.4)),
                            point(px(cx - 4.2), px(cy + 1.4)),
                            point(px(cx - 2.4), px(cy + 0.2)),
                            point(px(cx - 2.4), px(cy - 2.6)),
                        ];
                        let mut pb = PathBuilder::fill();
                        pb.add_polygon(&cap, true);
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, color);
                        }
                        let mut needle = PathBuilder::stroke(px(1.5));
                        needle.move_to(point(px(cx), px(cy + 1.0)));
                        needle.line_to(point(px(cx), px(cy + 5.2)));
                        if let Ok(path) = needle.build() {
                            window.paint_path(path, color);
                        }
                    }
                    TopbarIcon::Collapse => {
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx - 4.5), px(cy - 4.0)), size(px(9.0), px(1.5))),
                            color,
                        ));
                        let mut ch = PathBuilder::stroke(px(1.5));
                        ch.move_to(point(px(cx - 3.5), px(cy + 2.8)));
                        ch.line_to(point(px(cx), px(cy - 0.8)));
                        ch.line_to(point(px(cx + 3.5), px(cy + 2.8)));
                        if let Ok(path) = ch.build() {
                            window.paint_path(path, color);
                        }
                    }
                    TopbarIcon::Expand => {
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx - 4.5), px(cy + 2.6)), size(px(9.0), px(1.5))),
                            color,
                        ));
                        let mut ch = PathBuilder::stroke(px(1.5));
                        ch.move_to(point(px(cx - 3.5), px(cy - 3.2)));
                        ch.line_to(point(px(cx), px(cy + 0.5)));
                        ch.line_to(point(px(cx + 3.5), px(cy - 3.2)));
                        if let Ok(path) = ch.build() {
                            window.paint_path(path, color);
                        }
                    }
                    TopbarIcon::Close => {
                        let mut p1 = PathBuilder::stroke(px(1.5));
                        p1.move_to(point(px(cx - 3.8), px(cy - 3.8)));
                        p1.line_to(point(px(cx + 3.8), px(cy + 3.8)));
                        if let Ok(path) = p1.build() {
                            window.paint_path(path, color);
                        }
                        let mut p2 = PathBuilder::stroke(px(1.5));
                        p2.move_to(point(px(cx + 3.8), px(cy - 3.8)));
                        p2.line_to(point(px(cx - 3.8), px(cy + 3.8)));
                        if let Ok(path) = p2.build() {
                            window.paint_path(path, color);
                        }
                    }
                    TopbarIcon::ExternalLink => {
                        let mut box_p = PathBuilder::stroke(px(1.3));
                        box_p.move_to(point(px(cx - 0.5), px(cy - 4.0)));
                        box_p.line_to(point(px(cx - 4.2), px(cy - 4.0)));
                        box_p.line_to(point(px(cx - 4.2), px(cy + 4.0)));
                        box_p.line_to(point(px(cx + 3.8), px(cy + 4.0)));
                        box_p.line_to(point(px(cx + 3.8), px(cy + 0.3)));
                        if let Ok(path) = box_p.build() {
                            window.paint_path(path, color);
                        }
                        let mut arrow = PathBuilder::stroke(px(1.35));
                        arrow.move_to(point(px(cx + 1.0), px(cy - 4.0)));
                        arrow.line_to(point(px(cx + 4.2), px(cy - 4.0)));
                        arrow.line_to(point(px(cx + 4.2), px(cy - 0.8)));
                        if let Ok(path) = arrow.build() {
                            window.paint_path(path, color);
                        }
                        let mut diag = PathBuilder::stroke(px(1.35));
                        diag.move_to(point(px(cx - 0.6), px(cy + 0.6)));
                        diag.line_to(point(px(cx + 4.0), px(cy - 4.0)));
                        if let Ok(path) = diag.build() {
                            window.paint_path(path, color);
                        }
                    }
                    TopbarIcon::Search => {
                        let r = 3.4;
                        let gcx = cx - 1.0;
                        let gcy = cy - 1.0;
                        let mut ring = Vec::with_capacity(16);
                        for i in 0..16 {
                            let a = (i as f32) * std::f32::consts::TAU / 16.0;
                            ring.push(point(px(gcx + r * a.cos()), px(gcy + r * a.sin())));
                        }
                        let mut pb = PathBuilder::stroke(px(1.4));
                        pb.add_polygon(&ring, true);
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, color);
                        }
                        let mut handle = PathBuilder::stroke(px(1.5));
                        handle.move_to(point(px(gcx + 2.4), px(gcy + 2.4)));
                        handle.line_to(point(px(cx + 4.4), px(cy + 4.4)));
                        if let Ok(path) = handle.build() {
                            window.paint_path(path, color);
                        }
                    }
                    TopbarIcon::Settings => {}
                }
            },
        )
        .w(px(14.0))
        .h(px(14.0))
        .flex_shrink_0()
        .into_any_element(),
    }
}

/// Arcane purple bottom-left antique corner triangle badge (with dark inner outline).
pub fn antique_corner_badge() -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let h = f32::from(bounds.size.height);
            let pts_bg = [
                point(px(x0), px(y0 + h - 8.5)),
                point(px(x0 + 8.5), px(y0 + h)),
                point(px(x0), px(y0 + h)),
            ];
            let mut bg = PathBuilder::fill();
            bg.add_polygon(&pts_bg, true);
            if let Ok(path) = bg.build() {
                window.paint_path(path, rgba(0x10081CE6));
            }
            let pts_fg = [
                point(px(x0 + 0.8), px(y0 + h - 6.8)),
                point(px(x0 + 6.8), px(y0 + h - 0.8)),
                point(px(x0 + 0.8), px(y0 + h - 0.8)),
            ];
            let mut fg = PathBuilder::fill();
            fg.add_polygon(&pts_fg, true);
            if let Ok(path) = fg.build() {
                window.paint_path(path, rgb(0xB37EFF));
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Tarnished-brass focus pointer bridge connecting the focused kit slot into the sunken recipe well.
/// `slot_idx` dynamically resolves X from actual painted width (`444..460 DIP` elastic safe).
pub fn focus_slot_bridge(slot_idx: usize, theme: PanoramaTheme) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let slot_center_x = crate::core::ui_nav::focus_slot_center_x(w, slot_idx);
            let fx = x0 + slot_center_x;
            let base_y = y0 + h - 1.0;

            let notch_half = 7.5_f32;
            let fill_pts = [
                point(px(fx - notch_half), px(y0 + h + 0.5)),
                point(px(fx), px(y0 + 1.2)),
                point(px(fx + notch_half), px(y0 + h + 0.5)),
            ];
            let mut fill_pb = PathBuilder::fill();
            fill_pb.add_polygon(&fill_pts, true);
            if let Ok(path) = fill_pb.build() {
                window.paint_path(path, theme.well_obsidian);
            }

            let well_left = x0 + 6.0;
            let well_right = x0 + w - 6.0;
            let line_col = hex_alpha(0x4E3D2A, theme.alphas.border_alpha);
            window.paint_quad(fill(
                Bounds::new(
                    point(px(well_left), px(base_y)),
                    size(px((fx - notch_half - well_left).max(0.0)), px(1.0)),
                ),
                line_col,
            ));
            window.paint_quad(fill(
                Bounds::new(
                    point(px(fx + notch_half), px(base_y)),
                    size(px((well_right - (fx + notch_half)).max(0.0)), px(1.0)),
                ),
                line_col,
            ));

            let mut rim_pb = PathBuilder::stroke(px(1.2));
            rim_pb.move_to(point(px(fx - notch_half), px(base_y + 0.5)));
            rim_pb.line_to(point(px(fx), px(y0 + 1.4)));
            rim_pb.line_to(point(px(fx + notch_half), px(base_y + 0.5)));
            if let Ok(path) = rim_pb.build() {
                window.paint_path(path, theme.accent_gold_rim);
            }
        },
    )
    .w_full()
    .h(px(9.0))
    .into_any_element()
}

/// Paints Dota 2 Ref-05 style orthogonal tarnished-brass recipe tree connectors branching from
/// the parent stem into `card_count` (`1..=4`) evenly spaced component cards beneath (`px=8`, `gap=8`).
pub fn orthogonal_recipe_tree_connectors(card_count: usize, theme: PanoramaTheme) -> AnyElement {
    let n = card_count.clamp(1, 4);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);

            let pad = 8.0_f32;
            let gap = 8.0_f32;
            let card_w = (w - pad * 2.0 - gap * ((n - 1) as f32)) / (n as f32);
            let centers: Vec<f32> = (0..n)
                .map(|i| (x0 + pad + (i as f32) * (card_w + gap) + card_w * 0.5).round())
                .collect();
            let stem_x = (x0 + w * 0.5).round();
            let bus_y = (y0 + h * 0.48).round();

            let brass = theme.accent_brass_line;
            let hi = hex_alpha(0xCFA868, theme.alphas.border_alpha);

            // Parent center stem descending from header to horizontal bus
            window.paint_quad(fill(
                Bounds::new(point(px(stem_x - 0.5), px(y0)), size(px(1.5), px(bus_y - y0))),
                brass,
            ));

            if let (Some(&first), Some(&last)) = (centers.first(), centers.last()) {
                if n > 1 {
                    let bus_left = first.min(stem_x);
                    let bus_right = last.max(stem_x);
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(bus_left), px(bus_y)),
                            size(px(bus_right - bus_left + 1.5), px(1.5)),
                        ),
                        brass,
                    ));
                }
            }

            for &cx in &centers {
                window.paint_quad(fill(
                    Bounds::new(
                        point(px(cx - 0.5), px(bus_y)),
                        size(px(1.5), px(y0 + h - bus_y)),
                    ),
                    brass,
                ));
                let mut node = fill(
                    Bounds::new(point(px(cx - 1.5), px(bus_y - 1.0)), size(px(3.5), px(3.5))),
                    hi,
                );
                node.corner_radii = (1.75).into();
                window.paint_quad(node);
            }
        },
    )
    .w_full()
    .h(px(16.0))
    .into_any_element()
}

/// Subtle Panorama tarnished-brass & obsidian scrollbar rail overlaid on the right edge of
/// overflowing scroll containers (paints only when `max_offset.y > 2 DIP`, zero clutter when
/// content fits cleanly within the viewport).
pub fn panorama_scrollbar_indicator(handle: ScrollHandle, theme: PanoramaTheme) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let max_y = f32::from(handle.max_offset().y).abs();
            if max_y <= 2.0 {
                return;
            }
            let cur_y = (-f32::from(handle.offset().y)).clamp(0.0, max_y);
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let track_y = y0 + 2.0;
            let track_h = (h - 4.0).max(20.0);
            let track_w = 3.5_f32.min(w);
            let track_x = x0 + (w - track_w) * 0.5;

            let mut track = fill(
                Bounds::new(point(px(track_x), px(track_y)), size(px(track_w), px(track_h))),
                rgba_scaled(0x0A0810C4, theme.alphas.well_alpha),
            );
            track.corner_radii = (1.75).into();
            window.paint_quad(track);

            let ratio = (track_h / (track_h + max_y)).clamp(0.14, 0.88);
            let thumb_h = (track_h * ratio).clamp(24.0, (track_h - 4.0).max(24.0));
            let travel = (track_h - thumb_h).max(0.0);
            let thumb_y = track_y + (cur_y / max_y) * travel;

            let thumb_col_top = if theme.is_draft_slate() {
                hex_alpha(0x4E6378, theme.alphas.border_alpha)
            } else {
                hex_alpha(0xB89252, theme.alphas.border_alpha)
            };
            let thumb_col_bot = if theme.is_draft_slate() {
                hex_alpha(0x2B3846, theme.alphas.border_alpha)
            } else {
                hex_alpha(0x755B39, theme.alphas.border_alpha)
            };
            let mut thumb = fill(
                Bounds::new(point(px(track_x), px(thumb_y)), size(px(track_w), px(thumb_h))),
                linear_gradient(
                    180.0,
                    linear_color_stop(thumb_col_top, 0.0),
                    linear_color_stop(thumb_col_bot, 1.0),
                ),
            );
            thumb.corner_radii = (1.75).into();
            window.paint_quad(thumb);
        },
    )
    .absolute()
    .top(px(3.0))
    .bottom(px(3.0))
    .right(px(1.5))
    .w(px(4.5))
    .into_any_element()
}

// ============================================================================
// Authentic v2 Primitives: Scalloped Brass Theater Plaque, Fading Hairlines,
// Circular Bronze-Gear Augment Medallion, Faceted Gem Win-Rate Energy Bar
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

    // Start at top-left after corner arc
    pb.move_to(point(px(x0 + r), px(y0)));
    // Top edge -> top-right arc start
    pb.line_to(point(px(x1 - r), px(y0)));
    // Top-right concave arc centered at (x1, y0): theta pi -> pi/2
    for s in 1..=steps {
        let th = pi - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x1 + r * th.cos()), px(y0 + r * th.sin())));
    }
    // Right edge -> bottom-right arc start
    pb.line_to(point(px(x1), px(y1 - r)));
    // Bottom-right concave arc centered at (x1, y1): theta 3*pi/2 -> pi
    for s in 1..=steps {
        let th = 1.5 * pi - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x1 + r * th.cos()), px(y1 + r * th.sin())));
    }
    // Bottom edge -> bottom-left arc start
    pb.line_to(point(px(x0 + r), px(y1)));
    // Bottom-left concave arc centered at (x0, y1): theta 2*pi -> 3*pi/2
    for s in 1..=steps {
        let th = 2.0 * pi - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x0 + r * th.cos()), px(y1 + r * th.sin())));
    }
    // Left edge -> top-left arc start
    pb.line_to(point(px(x0), px(y0 + r)));
    // Top-left concave arc centered at (x0, y0): theta pi/2 -> 0
    for s in 1..=steps {
        let th = frac_pi_2 - (s as f32 / steps as f32) * frac_pi_2;
        pb.line_to(point(px(x0 + r * th.cos()), px(y0 + r * th.sin())));
    }
    pb.close();
}

/// Paints the authentic Dota 2 Midway backstage theater plaque: inverted concave corner notches,
/// double antique-brass hairline inlay (`#B89352` outer / `#5A4426` inner), warm bronze interior,
/// and subtle left/right domed bronze rivets (matching `梅肯斯姆 / 达贡之神力` column plaques).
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
            let notch_r = (h * 0.16).clamp(3.2, 4.8);

            // 1. Subtle drop shadow under plaque
            let mut sh_pb = PathBuilder::fill();
            build_scalloped_plaque_path(&mut sh_pb, x0, y0 + 1.0, x1, y1 + 1.2, notch_r);
            if let Ok(path) = sh_pb.build() {
                window.paint_path(path, rgba_scaled(0x040207AA, ca));
            }

            // 2. Main scalloped plaque fill
            let fill_col = if active {
                linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x3F2E28, ca), 0.0),
                    linear_color_stop(hex_alpha(0x221819, ca), 1.0),
                )
            } else {
                linear_gradient(
                    180.0,
                    linear_color_stop(hex_alpha(0x261D25, ca), 0.0),
                    linear_color_stop(hex_alpha(0x17111A, ca), 1.0),
                )
            };
            let mut fill_pb = PathBuilder::fill();
            build_scalloped_plaque_path(&mut fill_pb, x0, y0, x1, y1, notch_r);
            if let Ok(path) = fill_pb.build() {
                window.paint_path(path, fill_col);
            }

            // 3. Soft warm upper catchlight inside active plaque
            if active {
                let mut hi_pb = PathBuilder::fill();
                build_scalloped_plaque_path(
                    &mut hi_pb,
                    x0 + 1.5,
                    y0 + 1.2,
                    x1 - 1.5,
                    y0 + h * 0.45,
                    (notch_r - 1.0).max(1.5),
                );
                if let Ok(path) = hi_pb.build() {
                    window.paint_path(
                        path,
                        linear_gradient(
                            180.0,
                            linear_color_stop(rgba_scaled(0xE8BC6620, ca), 0.0),
                            linear_color_stop(rgba_scaled(0xE8BC6600, ca), 1.0),
                        ),
                    );
                }
            }

            // 4. Outer antique-brass hairline stroke (#B89352 active / #70573A quiet)
            let outer_col = if active {
                hex_alpha(0xB89352, ba)
            } else {
                hex_alpha(0x6D563B, ba * 0.90)
            };
            let mut outer_pb = PathBuilder::stroke(px(1.1));
            build_scalloped_plaque_path(&mut outer_pb, x0, y0, x1, y1, notch_r);
            if let Ok(path) = outer_pb.build() {
                window.paint_path(path, outer_col);
            }

            // 5. Inner delicate double-line antique-copper inlay (#5A4426)
            if w > 18.0 && h > 14.0 {
                let inset = 2.6;
                let inner_col = if active {
                    hex_alpha(0x6E5432, ba * 0.85)
                } else {
                    hex_alpha(0x3F3024, ba * 0.75)
                };
                let mut inner_pb = PathBuilder::stroke(px(0.8));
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
                paint_domed_rivet(window, x0 + 9.0, cy, 3.6, &theme);
                paint_domed_rivet(window, x1 - 9.0, cy, 3.6, &theme);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Interactive scalloped antique-brass theater plaque control (Midway archetype plaques & section bars).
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
    let hover_wash = linear_gradient(
        180.0,
        linear_color_stop(rgba_scaled(0xF5CE7A28, theme.alphas.card_alpha), 0.0),
        linear_color_stop(rgba_scaled(0xE8BC660E, theme.alphas.card_alpha), 1.0),
    );
    let press_wash = rgba_scaled(0x0A060E52, theme.alphas.card_alpha);
    let hover_rim = rgba_scaled(0xE8BC66A8, theme.alphas.border_alpha);
    let press_rim = rgba_scaled(0x181018C0, theme.alphas.border_alpha);
    let hover_shadow = vec![BoxShadow {
        color: rgba_scaled(0xE8BC6642, theme.alphas.border_alpha),
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(5.5),
        spread_radius: px(0.0),
        inset: false,
    }];
    let press_shadow = vec![BoxShadow {
        color: rgba_scaled(0x000000B8, theme.alphas.card_alpha),
        offset: Point::new(px(0.0), px(1.0)),
        blur_radius: px(2.5),
        spread_radius: px(0.0),
        inset: true,
    }];

    let mut outer = div()
        .id(ElementId::Name(id_str.clone()))
        .group(id_str.clone())
        .relative()
        .h(height)
        .rounded(px(1.5))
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
                        s.bg(press_wash).border_color(press_rim).pt(px(1.0))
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
/// Unifies Hover/Press states and respects `theme.click_through` without adding nested card borders.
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
    let hover_border = if theme.is_draft_slate() {
        rgba_scaled(0x6C8FB388, theme.alphas.border_alpha)
    } else {
        rgba_scaled(0xD8AE5892, theme.alphas.border_alpha)
    };
    let hover_shadow = vec![BoxShadow {
        color: if theme.is_draft_slate() {
            rgba_scaled(0x6C8FB330, theme.alphas.border_alpha)
        } else {
            rgba_scaled(0xE8BC6638, theme.alphas.border_alpha)
        },
        offset: Point::new(px(0.0), px(0.0)),
        blur_radius: px(4.0),
        spread_radius: px(0.0),
        inset: true,
    }];
    let press_shadow = vec![BoxShadow {
        color: rgba_scaled(0x000000A8, theme.alphas.card_alpha),
        offset: Point::new(px(0.0), px(1.0)),
        blur_radius: px(2.5),
        spread_radius: px(0.0),
        inset: true,
    }];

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
                    .pt(px(1.0))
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

/// Horizontally fading `1px` antique-copper (Midway) or dark-steel (Draft) hairline separator
/// for borderless recessed list wells (eliminates 90° Excel box-on-box clutter).
pub fn fading_hairline_divider(theme: PanoramaTheme) -> AnyElement {
    let ba = theme.alphas.border_alpha;
    let mid_col = if theme.is_draft_slate() {
        rgba_scaled(0x3B4E6268, ba)
    } else {
        rgba_scaled(0x8C6B4358, ba)
    };
    let edge_col = if theme.is_draft_slate() {
        rgba_scaled(0x3B4E6200, ba)
    } else {
        rgba_scaled(0x8C6B4300, ba)
    };
    div()
        .w_full()
        .h(px(1.0))
        .flex_shrink_0()
        .flex()
        .child(
            div()
                .w(gpui::relative(0.5))
                .h_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(edge_col, 0.0),
                    linear_color_stop(mid_col, 1.0),
                )),
        )
        .child(
            div()
                .w(gpui::relative(0.5))
                .h_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(mid_col, 0.0),
                    linear_color_stop(edge_col, 1.0),
                )),
        )
        .into_any_element()
}

/// Authentic Dota 2 Midway circular augment medallion (`26×26 DIP` default):
/// clips a real official ability / souvenir / item-affix icon into a crisp circle, ringed by
/// a 1.5px antique-bronze collar with 8 subtle gear notches and a rarity-colored aura rim.
pub fn circular_augment_medallion(
    icon: Option<Arc<Image>>,
    rarity_color: Hsla,
    size_px: f32,
    theme: PanoramaTheme,
) -> AnyElement {
    let inner = (size_px - 4.0).max(16.0);
    let ba = theme.alphas.border_alpha;

    let ring_overlay = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let cx = f32::from(bounds.origin.x + bounds.size.width * 0.5);
            let cy = f32::from(bounds.origin.y + bounds.size.height * 0.5);
            let r_outer = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5 - 1.1;
            let r_inner = (r_outer - 1.4).max(4.0);

            // 1. 8 subtle antique-bronze perimeter gear notches (echoing game shop card emblem)
            let notch_col = hex_alpha(0x9A7A49, ba);
            for i in 0..8 {
                let ang = (i as f32 / 8.0) * std::f32::consts::TAU;
                let nx = cx + (r_outer + 0.65) * ang.cos();
                let ny = cy + (r_outer + 0.65) * ang.sin();
                let mut tooth = fill(
                    Bounds::new(point(px(nx - 1.1), px(ny - 1.1)), size(px(2.2), px(2.2))),
                    notch_col,
                );
                tooth.corner_radii = (0.7).into();
                window.paint_quad(tooth);
            }

            // 2. Dark recessed outer seal circle
            let segs = 28usize;
            let mut seal_pb = PathBuilder::stroke(px(2.2));
            for s in 0..=segs {
                let a = (s as f32 / segs as f32) * std::f32::consts::TAU;
                let pt = point(px(cx + (r_outer + 0.2) * a.cos()), px(cy + (r_outer + 0.2) * a.sin()));
                if s == 0 {
                    seal_pb.move_to(pt);
                } else {
                    seal_pb.line_to(pt);
                }
            }
            if let Ok(path) = seal_pb.build() {
                window.paint_path(path, rgba_scaled(0x07050AD8, ba));
            }

            // 3. Antique bronze metallic ring (1.5px)
            let mut brass_pb = PathBuilder::stroke(px(1.5));
            for s in 0..=segs {
                let a = (s as f32 / segs as f32) * std::f32::consts::TAU;
                let pt = point(px(cx + r_outer * a.cos()), px(cy + r_outer * a.sin()));
                if s == 0 {
                    brass_pb.move_to(pt);
                } else {
                    brass_pb.line_to(pt);
                }
            }
            if let Ok(path) = brass_pb.build() {
                window.paint_path(path, hex_alpha(0xC59E5C, ba));
            }

            // 4. Rarity-tinted crisp inner energy halo (1.0px)
            let mut rar_col = rarity_color;
            rar_col.a = (rar_col.a * 0.92).clamp(0.0, 1.0);
            let mut rar_pb = PathBuilder::stroke(px(1.1));
            for s in 0..=segs {
                let a = (s as f32 / segs as f32) * std::f32::consts::TAU;
                let pt = point(px(cx + r_inner * a.cos()), px(cy + r_inner * a.sin()));
                if s == 0 {
                    rar_pb.move_to(pt);
                } else {
                    rar_pb.line_to(pt);
                }
            }
            if let Ok(path) = rar_pb.build() {
                window.paint_path(path, rar_col);
            }
        },
    )
    .absolute()
    .inset_0();

    let mut glow_col = rarity_color;
    glow_col.a = 0.24 * theme.alphas.card_alpha;

    let mut medallion = div()
        .relative()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded_full()
        .bg(glow_col)
        .flex()
        .items_center()
        .justify_center();

    let mut inner_disc = div()
        .w(px(inner))
        .h(px(inner))
        .rounded_full()
        .overflow_hidden()
        .bg(theme.socket_frame_black)
        .flex()
        .items_center()
        .justify_center();

    if let Some(im) = icon {
        inner_disc = inner_disc.child(
            img(im)
                .w(px(inner))
                .h(px(inner))
                .rounded_full()
                .object_fit(ObjectFit::Cover),
        );
    } else {
        inner_disc = inner_disc.child(diamond_emblem(inner * 0.42, rarity_color));
    }

    medallion = medallion.child(inner_disc).child(ring_overlay);
    medallion.into_any_element()
}

/// Faceted gemstone Radiant-vs-Dire win-rate energy trough (`10.0 DIP` high) for Mode 1 Draft BP:
/// replaces flat web progress bars with deeply recessed steel rails, faceted emerald (`#185C3B ->
/// #2FA86B`) vs ember crimson (`#6B1D19 -> #C83E35`) gem ridges, and a luminous silver `50%` needle.
pub fn faceted_gem_winrate_bar(rad_pct: f32, theme: PanoramaTheme) -> AnyElement {
    let clamped = rad_pct.clamp(5.0, 95.0) / 100.0;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let x0 = f32::from(bounds.origin.x);
            let y0 = f32::from(bounds.origin.y);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w < 20.0 || h < 4.0 {
                return;
            }
            let ca = theme.alphas.card_alpha;
            let ba = theme.alphas.border_alpha;

            // 1. Deeply recessed brushed dark-steel trough frame
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(h))),
                hex_alpha(0x05080C, ca),
            ));
            // Top dark shadow lip + bottom subtle metallic catchlight
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(1.0))),
                hex_alpha(0x1D2732, ba),
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0 + h - 1.0)), size(px(w), px(1.0))),
                hex_alpha(0x364656, ba),
            ));

            let ix = x0 + 1.5;
            let iy = y0 + 1.5;
            let iw = (w - 3.0).max(4.0);
            let ih = (h - 3.0).max(2.0);
            let split_x = ix + iw * clamped;
            let rad_w = (split_x - ix).max(2.0);
            let dire_w = (ix + iw - split_x).max(2.0);
            let upper_h = (ih * 0.48).max(1.5);
            let lower_h = (ih - upper_h).max(1.0);

            // 2. Left Radiant faceted emerald gemstone bar
            // Upper lit facet: #185C3B -> #2FA86B
            window.paint_quad(fill(
                Bounds::new(point(px(ix), px(iy)), size(px(rad_w), px(upper_h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0x1C6B44, ca), 0.0),
                    linear_color_stop(hex_alpha(0x3BD07E, ca), 1.0),
                ),
            ));
            // Lower deep shadow facet: #0F3E27 -> #1B6842
            window.paint_quad(fill(
                Bounds::new(point(px(ix), px(iy + upper_h)), size(px(rad_w), px(lower_h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0x103E27, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1D6E46, ca), 1.0),
                ),
            ));
            // Specular crystal ridge line along upper facet crest
            window.paint_quad(fill(
                Bounds::new(point(px(ix), px(iy)), size(px(rad_w), px(1.0))),
                linear_gradient(
                    90.0,
                    linear_color_stop(rgba_scaled(0x7CF5B455, ca), 0.0),
                    linear_color_stop(rgba_scaled(0xA8FFD099, ca), 1.0),
                ),
            ));

            // 3. Right Dire faceted ember-crimson gemstone bar
            // Upper lit facet: #C83E35 -> #6B1D19
            window.paint_quad(fill(
                Bounds::new(point(px(split_x), px(iy)), size(px(dire_w), px(upper_h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0xD8483D, ca), 0.0),
                    linear_color_stop(hex_alpha(0x78211C, ca), 1.0),
                ),
            ));
            // Lower deep ember facet: #82231E -> #461210
            window.paint_quad(fill(
                Bounds::new(
                    point(px(split_x), px(iy + upper_h)),
                    size(px(dire_w), px(lower_h)),
                ),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0x8A2520, ca), 0.0),
                    linear_color_stop(hex_alpha(0x471310, ca), 1.0),
                ),
            ));
            // Specular ember crest highlight
            window.paint_quad(fill(
                Bounds::new(point(px(split_x), px(iy)), size(px(dire_w), px(1.0))),
                linear_gradient(
                    90.0,
                    linear_color_stop(rgba_scaled(0xFF968AA8, ca), 0.0),
                    linear_color_stop(rgba_scaled(0xFF7B6E44, ca), 1.0),
                ),
            ));

            // 4. Crisp obsidian seam at live win-rate boundary
            window.paint_quad(fill(
                Bounds::new(point(px(split_x - 0.5), px(iy)), size(px(1.0), px(ih))),
                rgba_scaled(0x05080CE0, ba),
            ));

            // 5. Luminous silver-white 50% center calibration needle
            let mid_x = x0 + w * 0.5;
            window.paint_quad(fill(
                Bounds::new(point(px(mid_x - 1.5), px(y0)), size(px(3.0), px(h))),
                rgba_scaled(0x05080CC8, ba),
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(mid_x - 0.6), px(y0 - 0.5)), size(px(1.2), px(h + 1.0))),
                hex_alpha(0xECF4FC, ba),
            ));
        },
    )
    .w_full()
    .h(px(10.0))
    .flex_shrink_0()
    .into_any_element()
}
