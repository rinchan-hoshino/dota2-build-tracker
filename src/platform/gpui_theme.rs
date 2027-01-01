//! Panorama Dark-Timber & Tarnished-Brass Stage HUD visual design system (v0.6+).
//!
//! Calibrated directly against the approved DBT Midway styleframe and `DIVERGE_DESIGN.md` §2:
//! - `PanoramaTheme::resolve(opacity, click_through)` binds every surface, molding, woodgrain,
//!   bevel face, obsidian well, and foreground token to `SurfaceAlphaProfile` (zero opaque
//!   hardcoded backplates that would break `LightGlass` / `Translucent` / click-through modes).
//! - Floating popovers & modals use `PanoramaTheme::for_popover()` (locked `>= 0.96` occlusion).
//! - Platform native single-family DirectWrite / CoreText font constants (ZERO comma-separated
//!   CSS fallback lists).

use std::sync::Arc;

use gpui::{
    hsla, linear_color_stop, linear_gradient, px, rgb, rgba, Background, BoxShadow, FontFeatures,
    Hsla, Point,
};

use crate::core::model::{AppMode, OpacityPreset, SurfaceAlphaProfile};
use crate::core::ui_nav::Rgba8;

/// Dual-mode authentic native material skin:
/// - `MidwayTheater`: Dota 2 Midway of Madness traveling puppet-theater backstage (deep plum-walnut
///   fine wood, dark crimson velvet curtain wash, antique tarnished brass plaques).
/// - `DraftSlate`: Dota 2 Ranked Draft Panorama HUD (deep cold obsidian slate, cool atmospheric
///   mist vignette, brushed dark steel-slate borders — zero woodgrain, zero warm brass clutter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanoramaSkin {
    MidwayTheater,
    DraftSlate,
}

// ============================================================================
// Exact Geometry Contracts (DIP @ 1x; Retina @2x -> 920 x 1200 px)
// ============================================================================

pub const WINDOW_W_DIP: f32 = 460.0;
pub const WINDOW_H_DIP: f32 = 600.0;
/// 1px outer obsidian seal + 1px directional tarnished brass molding.
pub const OUTER_MOLDING_DIP: f32 = crate::core::ui_nav::OUTER_MOLDING_DIP;
pub const CONTENT_PAD_X_DIP: f32 = 4.0;

pub const TOP_BAR_H_DIP: f32 = 38.0;
pub const STATUS_BAR_H_DIP: f32 = 22.0;
pub const COLLAPSED_W_DIP: f32 = 184.0;
pub const COLLAPSED_H_DIP: f32 = 36.0;
pub const MIDWAY_COLLAPSED_W_DIP: f32 = 280.0;
pub const MIDWAY_COLLAPSED_H_DIP: f32 = 84.0;
pub const COLLAPSED_TOP_ROW_H_DIP: f32 = 32.0;

#[allow(dead_code)]
pub const HERO_POD_H_DIP: f32 = 44.0;
#[allow(dead_code)]
pub const MIDWAY_ARCH_CAPSULE_H_DIP: f32 = 30.0;
#[allow(dead_code)]
pub const MIDWAY_SECTION_BAR_H_DIP: f32 = 28.0;
#[allow(dead_code)]
pub const KIT_EXPANDED_H_DIP: f32 = 204.0;
#[allow(dead_code)]
pub const MIDWAY_KIT_ROW_H_DIP: f32 = 62.0;
#[allow(dead_code)]
pub const KIT_SLOT_GAP_DIP: f32 = 2.0;

// Lossless Valve official asset dimensions (zero 1:1 squeezing)
#[allow(dead_code)]
pub const HERO_PORTRAIT_W_DIP: f32 = 64.0; // 16:9 (@2x = 128 x 72 px)
#[allow(dead_code)]
pub const HERO_PORTRAIT_H_DIP: f32 = 36.0;
#[allow(dead_code)]
pub const MIDWAY_KIT_ICON_W_DIP: f32 = 44.0; // 11:8 (@2x = 88 x 64 px exact 1:1 native texel)
#[allow(dead_code)]
pub const MIDWAY_KIT_ICON_H_DIP: f32 = 32.0;
#[allow(dead_code)]
pub const RECIPE_SUB_ICON_W_DIP: f32 = 36.0; // ~11:8
#[allow(dead_code)]
pub const RECIPE_SUB_ICON_H_DIP: f32 = 26.0;
#[allow(dead_code)]
pub const FLEX_ICON_W_DIP: f32 = 28.0; // ~11:8
#[allow(dead_code)]
pub const FLEX_ICON_H_DIP: f32 = 20.0;

// ============================================================================
// Platform Single-Family Font Stacks (ZERO commas — DirectWrite invariant)
// ============================================================================

#[cfg(target_os = "macos")]
pub const FONT_DISPLAY: &str = "Songti SC";
#[cfg(not(target_os = "macos"))]
pub const FONT_DISPLAY: &str = "Microsoft YaHei UI";

#[cfg(target_os = "macos")]
pub const FONT_UI: &str = "PingFang SC";
#[cfg(not(target_os = "macos"))]
pub const FONT_UI: &str = "Microsoft YaHei UI";

#[cfg(target_os = "macos")]
pub const FONT_NUM: &str = "Helvetica Neue";
#[cfg(not(target_os = "macos"))]
pub const FONT_NUM: &str = "Segoe UI";

/// Tabular numerals (`tnum = 1`) for aligned win rates, percentages, gold, and round counters.
pub fn tnum_features() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

// ============================================================================
// Color Helpers
// ============================================================================

#[inline]
pub fn hex_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = rgb(hex).into();
    c.a = alpha.clamp(0.0, 1.0);
    c
}

/// Convert `0xRRGGBBAA` hex and scale its embedded alpha channel by `scale`.
#[inline]
pub fn rgba_scaled(hex_rgba: u32, scale: f32) -> Hsla {
    let mut c: Hsla = rgba(hex_rgba).into();
    c.a = (c.a * scale).clamp(0.0, 1.0);
    c
}

/// Convert single-source `Rgba8` color into GPUI `Hsla` with identical RGB + alpha channels.
#[inline]
#[allow(dead_code)]
pub fn rgba8_to_hsla(c: Rgba8) -> Hsla {
    let hex = ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32);
    hex_alpha(hex, c.a)
}

// ============================================================================
// PanoramaTheme (Single Source of Truth for Window 2 Surface & Semantic Tokens)
// ============================================================================

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct PanoramaTheme {
    pub skin: PanoramaSkin,
    pub opacity: OpacityPreset,
    pub click_through: bool,
    pub alphas: SurfaceAlphaProfile,

    // Outer forged frame (scaled by `border_alpha`)
    pub frame_outer_seal: Hsla,
    pub frame_brass_top: Hsla,
    pub frame_brass_side: Hsla,
    pub frame_brass_bottom: Hsla,
    pub frame_inner_groove: Hsla,

    // Rivets & corner brackets (scaled by `border_alpha`)
    pub rivet_socket: Hsla,
    pub rivet_ring: Hsla,
    pub rivet_core_hi: Hsla,
    pub rivet_core_lo: Hsla,
    pub rivet_specular: Hsla,
    pub bracket_lit: Hsla,
    pub bracket_mid: Hsla,
    pub bracket_shadow: Hsla,

    // Stage backdrop (scaled by `bg_alpha`)
    pub stage_top: Hsla,
    pub stage_bottom: Hsla,
    pub plank_seam_dark: Hsla,
    pub plank_seam_light: Hsla,

    // Text hierarchy (scaled by `foreground_alpha`; >= 4.5:1 WCAG AA on dark surfaces)
    pub text_ivory: Hsla,
    pub text_sand: Hsla,
    pub text_ash: Hsla,
    pub text_muted: Hsla,
    pub text_emerald_soft: Hsla,
    pub text_emerald_bright: Hsla,
    pub text_dire_red: Hsla,

    // Accents & semantic colors
    pub accent_gold_coin: Hsla,
    pub accent_gold_crown: Hsla,
    pub accent_gold_rim: Hsla,
    pub accent_brass_line: Hsla,
    pub buyable_gold_top: Hsla,
    pub buyable_gold_side: Hsla,
    pub buyable_gold_bot: Hsla,
    pub tier_t0: Hsla,
    pub tier_t1: Hsla,
    pub tier_t2: Hsla,
    pub tier_t3: Hsla,
    pub antique_purple: Hsla,
    pub danger_crimson: Hsla,
    pub online_emerald: Hsla,
    pub radiant_green: Hsla,
    pub dire_crimson: Hsla,
    pub rarity_common: Hsla,
    pub rarity_uncommon: Hsla,
    pub rarity_rare: Hsla,
    pub rarity_legendary: Hsla,

    // Sunken obsidian well & sockets
    pub well_obsidian: Hsla,
    pub well_bottom_rim: Hsla,
    pub socket_frame_black: Hsla,
    pub socket_owned_border: Hsla,
}

#[allow(dead_code)]
impl PanoramaTheme {
    pub fn resolve(opacity: OpacityPreset, click_through: bool) -> Self {
        Self::resolve_skin(PanoramaSkin::MidwayTheater, opacity, click_through)
    }

    pub fn resolve_for_mode(mode: AppMode, opacity: OpacityPreset, click_through: bool) -> Self {
        let skin = match mode {
            AppMode::DraftBp => PanoramaSkin::DraftSlate,
            AppMode::Midway => PanoramaSkin::MidwayTheater,
        };
        Self::resolve_skin(skin, opacity, click_through)
    }

    pub fn resolve_skin(
        skin: PanoramaSkin,
        opacity: OpacityPreset,
        click_through: bool,
    ) -> Self {
        let alphas = opacity.surface_alphas(click_through);
        Self::from_alphas(skin, opacity, click_through, alphas)
    }

    #[inline]
    pub fn is_draft_slate(&self) -> bool {
        self.skin == PanoramaSkin::DraftSlate
    }

    fn from_alphas(
        skin: PanoramaSkin,
        opacity: OpacityPreset,
        click_through: bool,
        alphas: SurfaceAlphaProfile,
    ) -> Self {
        let bg_a = alphas.bg_alpha;
        let card_a = alphas.card_alpha;
        let well_a = alphas.well_alpha;
        let border_a = alphas.border_alpha;
        let fg_a = alphas.foreground_alpha;

        match skin {
            PanoramaSkin::MidwayTheater => Self {
                skin,
                opacity,
                click_through,
                alphas,

                frame_outer_seal: hex_alpha(0x060408, border_a),
                frame_brass_top: hex_alpha(0xB89352, border_a),
                frame_brass_side: hex_alpha(0x735B3A, border_a),
                frame_brass_bottom: hex_alpha(0x3A2B1B, border_a),
                frame_inner_groove: hex_alpha(0x0A070D, border_a),

                rivet_socket: hex_alpha(0x140D09, border_a),
                rivet_ring: hex_alpha(0x5A4426, border_a),
                rivet_core_hi: hex_alpha(0xDEB97A, border_a),
                rivet_core_lo: hex_alpha(0x745836, border_a),
                rivet_specular: rgba_scaled(0xFFF5DAE0, border_a),
                bracket_lit: hex_alpha(0xB89352, border_a),
                bracket_mid: hex_alpha(0x6E5536, border_a),
                bracket_shadow: hex_alpha(0x2B2014, border_a),

                stage_top: hex_alpha(0x17111A, bg_a),
                stage_bottom: hex_alpha(0x110C14, bg_a),
                plank_seam_dark: rgba_scaled(0x08050B24, bg_a),
                plank_seam_light: rgba_scaled(0x2C213318, bg_a),

                text_ivory: hex_alpha(0xF5EFE4, fg_a),
                text_sand: hex_alpha(0xD0C1AA, fg_a),
                text_ash: hex_alpha(0xA69888, fg_a),
                text_muted: hex_alpha(0x8D7F73, fg_a),
                text_emerald_soft: hex_alpha(0x96C9A6, fg_a),
                text_emerald_bright: hex_alpha(0x4EC976, fg_a),
                text_dire_red: hex_alpha(0xE26A58, fg_a),

                accent_gold_coin: hex_alpha(0xF2C45A, fg_a),
                accent_gold_crown: hex_alpha(0xE6BA64, fg_a),
                accent_gold_rim: hex_alpha(0xB89352, border_a),
                accent_brass_line: hex_alpha(0x7C613B, border_a),
                buyable_gold_top: hex_alpha(0xE5BC62, border_a),
                buyable_gold_side: hex_alpha(0xB88E3E, border_a),
                buyable_gold_bot: hex_alpha(0x6D5120, border_a),
                tier_t0: hex_alpha(0x63CEE8, fg_a),
                tier_t1: hex_alpha(0xD8AD5C, fg_a),
                tier_t2: hex_alpha(0x7A6244, border_a),
                tier_t3: hex_alpha(0x3E3648, border_a),
                antique_purple: hex_alpha(0xA974FF, fg_a),
                danger_crimson: hex_alpha(0xC93B3B, fg_a),
                online_emerald: hex_alpha(0x45B76B, fg_a),
                radiant_green: hex_alpha(0x45B76B, fg_a),
                dire_crimson: hex_alpha(0xC93B3B, fg_a),
                // Authentic Midway of Madness shop card rarity palette:
                rarity_common: hex_alpha(0x2E7D47, fg_a),
                rarity_uncommon: hex_alpha(0x2E66A8, fg_a),
                rarity_rare: hex_alpha(0x7A3FA8, fg_a),
                rarity_legendary: hex_alpha(0xC8963E, fg_a),

                well_obsidian: hex_alpha(0x0D0A10, well_a),
                well_bottom_rim: hex_alpha(0x2D2334, border_a),
                socket_frame_black: hex_alpha(0x07050A, card_a),
                socket_owned_border: hex_alpha(0x358854, border_a),
            },
            PanoramaSkin::DraftSlate => Self {
                skin,
                opacity,
                click_through,
                alphas,

                frame_outer_seal: hex_alpha(0x05080B, border_a),
                frame_brass_top: hex_alpha(0x485B6E, border_a),
                frame_brass_side: hex_alpha(0x2C3845, border_a),
                frame_brass_bottom: hex_alpha(0x141B22, border_a),
                frame_inner_groove: hex_alpha(0x070A0E, border_a),

                rivet_socket: hex_alpha(0x080C11, border_a),
                rivet_ring: hex_alpha(0x283440, border_a),
                rivet_core_hi: hex_alpha(0x6C8299, border_a),
                rivet_core_lo: hex_alpha(0x2A3643, border_a),
                rivet_specular: rgba_scaled(0xDCEBFFCC, border_a),
                bracket_lit: hex_alpha(0x4D6073, border_a),
                bracket_mid: hex_alpha(0x313F4D, border_a),
                bracket_shadow: hex_alpha(0x121820, border_a),

                stage_top: hex_alpha(0x0E1318, bg_a),
                stage_bottom: hex_alpha(0x090C10, bg_a),
                plank_seam_dark: rgba_scaled(0x05080B00, bg_a),
                plank_seam_light: rgba_scaled(0x1C283600, bg_a),

                text_ivory: hex_alpha(0xF0F5FA, fg_a),
                text_sand: hex_alpha(0xB8C6D4, fg_a),
                text_ash: hex_alpha(0x8899AA, fg_a),
                text_muted: hex_alpha(0x677888, fg_a),
                text_emerald_soft: hex_alpha(0x8AD4A6, fg_a),
                text_emerald_bright: hex_alpha(0x3BD07E, fg_a),
                text_dire_red: hex_alpha(0xE86254, fg_a),

                // Restrained champagne gold strictly for active focus & top pick deltas
                accent_gold_coin: hex_alpha(0xDFBA68, fg_a),
                accent_gold_crown: hex_alpha(0xC9A45C, fg_a),
                accent_gold_rim: hex_alpha(0xC9A45C, border_a),
                accent_brass_line: hex_alpha(0x3B4A59, border_a),
                buyable_gold_top: hex_alpha(0xC9A45C, border_a),
                buyable_gold_side: hex_alpha(0x8E7442, border_a),
                buyable_gold_bot: hex_alpha(0x3B301C, border_a),
                tier_t0: hex_alpha(0x5AC2E0, fg_a),
                tier_t1: hex_alpha(0xC9A45C, fg_a),
                tier_t2: hex_alpha(0x475A6E, border_a),
                tier_t3: hex_alpha(0x28333E, border_a),
                antique_purple: hex_alpha(0x9E72EB, fg_a),
                danger_crimson: hex_alpha(0xC83E35, fg_a),
                online_emerald: hex_alpha(0x2ECC71, fg_a),
                radiant_green: hex_alpha(0x2ECC71, fg_a),
                dire_crimson: hex_alpha(0xE04838, fg_a),
                rarity_common: hex_alpha(0x2E7D47, fg_a),
                rarity_uncommon: hex_alpha(0x2E66A8, fg_a),
                rarity_rare: hex_alpha(0x7A3FA8, fg_a),
                rarity_legendary: hex_alpha(0xC8963E, fg_a),

                well_obsidian: hex_alpha(0x070A0E, well_a),
                well_bottom_rim: hex_alpha(0x232F3B, border_a),
                socket_frame_black: hex_alpha(0x05080C, card_a),
                socket_owned_border: hex_alpha(0x2ECC71, border_a),
            },
        }
    }

    /// High-occlusion variant for floating popovers & modals (`Settings`, `About`, `IME Search`),
    /// enforcing `>= 0.96` surface alpha so underlying item text never bleeds through.
    pub fn for_popover(&self) -> Self {
        let alphas = SurfaceAlphaProfile {
            bg_alpha: self.alphas.card_alpha.max(0.96),
            card_alpha: self.alphas.card_alpha.max(0.96),
            well_alpha: self.alphas.well_alpha.max(0.96),
            border_alpha: self.alphas.border_alpha.max(0.98),
            foreground_alpha: 1.0,
        };
        Self::from_alphas(self.skin, self.opacity, false, alphas)
    }

    /// Top & bottom bar alpha channel per §2.1: `(bg_alpha + 0.03).min(0.99)`, `0.68` in click-through.
    #[inline]
    pub fn bar_alpha(&self) -> f32 {
        if self.click_through {
            0.68
        } else {
            (self.alphas.bg_alpha + 0.03).min(0.99)
        }
    }

    /// Floating popover / modal panel occlusion alpha (`>= 0.96`).
    #[inline]
    pub fn popover_alpha(&self) -> f32 {
        self.alphas.card_alpha.max(0.96)
    }

    pub fn stage_gradient(&self) -> Background {
        linear_gradient(
            180.0,
            linear_color_stop(self.stage_top, 0.0),
            linear_color_stop(self.stage_bottom, 1.0),
        )
    }

    pub fn topbar_surface(&self) -> Background {
        let a = self.bar_alpha();
        if self.is_draft_slate() {
            linear_gradient(
                180.0,
                linear_color_stop(hex_alpha(0x161E26, a), 0.0),
                linear_color_stop(hex_alpha(0x0D1218, a), 1.0),
            )
        } else {
            linear_gradient(
                180.0,
                linear_color_stop(hex_alpha(0x28151E, a), 0.0),
                linear_color_stop(hex_alpha(0x150F19, a), 1.0),
            )
        }
    }

    pub fn statusbar_surface(&self) -> Hsla {
        if self.is_draft_slate() {
            hex_alpha(0x0A0E13, self.bar_alpha())
        } else {
            hex_alpha(0x100B13, self.bar_alpha())
        }
    }

    pub fn popover_surface(&self) -> Background {
        let a = self.popover_alpha();
        if self.is_draft_slate() {
            linear_gradient(
                180.0,
                linear_color_stop(hex_alpha(0x151D26, a), 0.0),
                linear_color_stop(hex_alpha(0x0C1016, a), 1.0),
            )
        } else {
            linear_gradient(
                180.0,
                linear_color_stop(hex_alpha(0x201725, a), 0.0),
                linear_color_stop(hex_alpha(0x120D16, a), 1.0),
            )
        }
    }

    /// Semi-translucent recessed band for compact kit / obsidian rows.
    pub fn kit_compact_band(&self) -> Background {
        let a = self.alphas.card_alpha;
        if self.is_draft_slate() {
            linear_gradient(
                180.0,
                linear_color_stop(rgba_scaled(0x0C1219B8, a), 0.0),
                linear_color_stop(rgba_scaled(0x080C11C8, a), 1.0),
            )
        } else {
            linear_gradient(
                180.0,
                linear_color_stop(rgba_scaled(0x110C15A8, a), 0.0),
                linear_color_stop(rgba_scaled(0x0B0810BC, a), 1.0),
            )
        }
    }

    /// Warm dark-timber active stage bay for expanded Kit `#1`.
    pub fn kit_expanded_bay(&self) -> Background {
        let a = self.alphas.card_alpha;
        linear_gradient(
            180.0,
            linear_color_stop(rgba_scaled(0x251C22D4, a), 0.0),
            linear_color_stop(rgba_scaled(0x151018DE, a), 1.0),
        )
    }

    /// Ref-08 deep matte emerald recessed slot for owned components.
    pub fn socket_owned_emerald(&self) -> Background {
        let a = self.alphas.card_alpha;
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x112118, a), 0.0),
            linear_color_stop(hex_alpha(0x0A140F, a), 1.0),
        )
    }

    /// Ref-08 warm lit golden-bronze face for immediately buyable components.
    pub fn card_buyable_gold(&self) -> Background {
        let a = self.alphas.card_alpha;
        linear_gradient(
            180.0,
            linear_color_stop(hex_alpha(0x41331F, a), 0.0),
            linear_color_stop(hex_alpha(0x241C14, a), 1.0),
        )
    }

    /// Ref-09 muted teal-timber row strip for read-only Souvenir rankings.
    pub fn souvenir_row_surface(&self) -> Hsla {
        rgba_scaled(0x132223B8, self.alphas.card_alpha)
    }

    pub fn well_inset_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: rgba_scaled(0x000000C4, self.alphas.well_alpha),
            offset: Point::new(px(0.0), px(1.0)),
            blur_radius: px(2.5),
            spread_radius: px(0.0),
            inset: true,
        }]
    }
}

/// Helper for programmatic HSLA tinting.
#[inline]
#[allow(dead_code)]
pub fn tint_hsla(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    hsla(h, s, l, a)
}
