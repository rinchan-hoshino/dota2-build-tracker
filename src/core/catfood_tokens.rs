//! Zero-dependency, Rust 2021 compatible DBT theme & density tokens.
//! Intended for Direct2D, GPUI, Win32, or headless Rust consumers without binding `windows` or `gpui`.
#![allow(dead_code)]

/// Compile-time RGB + alpha color token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorToken {
    pub rgb: u32,
    pub alpha: f32,
}

impl ColorToken {
    #[must_use]
    pub const fn new(rgb: u32, alpha: f32) -> Self {
        Self { rgb, alpha }
    }

    #[must_use]
    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self { rgb: self.rgb, alpha }
    }

    #[must_use]
    pub const fn r8(self) -> u8 {
        ((self.rgb >> 16) & 0xff) as u8
    }

    #[must_use]
    pub const fn g8(self) -> u8 {
        ((self.rgb >> 8) & 0xff) as u8
    }

    #[must_use]
    pub const fn b8(self) -> u8 {
        (self.rgb & 0xff) as u8
    }

    #[must_use]
    pub const fn a(self) -> f32 {
        if self.alpha < 0.0 {
            0.0
        } else if self.alpha > 1.0 {
            1.0
        } else {
            self.alpha
        }
    }

    #[must_use]
    pub const fn a8(self) -> u8 {
        (self.a() * 255.0 + 0.5) as u8
    }

    #[must_use]
    pub const fn r(self) -> f32 {
        self.r8() as f32 / 255.0
    }

    #[must_use]
    pub const fn g(self) -> f32 {
        self.g8() as f32 / 255.0
    }

    #[must_use]
    pub const fn b(self) -> f32 {
        self.b8() as f32 / 255.0
    }

    #[must_use]
    pub const fn rgba_f32(self) -> [f32; 4] {
        [self.r(), self.g(), self.b(), self.a()]
    }

    #[must_use]
    pub const fn argb_u32(self) -> u32 {
        ((self.a8() as u32) << 24) | (self.rgb & 0x00ff_ffff)
    }

    #[must_use]
    pub const fn rgba_u32(self) -> u32 {
        ((self.rgb & 0x00ff_ffff) << 8) | (self.a8() as u32)
    }

    #[must_use]
    pub const fn abgr_u32(self) -> u32 {
        ((self.a8() as u32) << 24)
            | ((self.b8() as u32) << 16)
            | ((self.g8() as u32) << 8)
            | (self.r8() as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowSpec {
    pub color: ColorToken,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub inset: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DensitySpec {
    pub id: &'static str,
    pub text_display: f32,
    pub text_h1: f32,
    pub text_h2: f32,
    pub text_body: f32,
    pub text_ui: f32,
    pub text_meta: f32,
    pub ctl_h: f32,
    pub ctl_h_sm: f32,
    pub panel_pad: f32,
    pub row_pad_y: f32,
    pub gap: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeometrySpec {
    pub radius_xs: f32,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub radius_xl: f32,
    pub border_width: f32,
    pub panel_cap_height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialSpec {
    pub uses_specular_top_rim: bool,
    pub uses_ambient_glow: bool,
    pub uses_pressed_pit: bool,
    pub press_translate_y_px: f32,
    pub press_scale: f32,
    pub switch_press_stretch_px: f32,
    pub uses_spring_overshoot: bool,
    pub optical_text_nudge_y: f32,
    pub backdrop_blur_px: f32,
    pub backdrop_saturate_pct: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSpec {
    pub press_ms: u16,
    pub fast_ms: u16,
    pub normal_ms: u16,
    pub modal_in_ms: u16,
    pub modal_out_ms: u16,
    pub hover_rim_gain: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModePalette {
    pub is_dark: bool,
    pub bg_canvas: ColorToken,
    pub bg_surface_1: ColorToken,
    pub bg_surface_2: ColorToken,
    pub bg_surface_3: ColorToken,
    pub bg_sunken: ColorToken,
    pub bg_overlay: ColorToken,
    pub bg_input: ColorToken,
    pub bg_hover: ColorToken,
    pub bg_active: ColorToken,
    pub glass_canvas: ColorToken,
    pub glass_panel: ColorToken,
    pub glass_elevated: ColorToken,
    pub glass_header: ColorToken,
    pub fg_primary: ColorToken,
    pub fg_secondary: ColorToken,
    pub fg_muted: ColorToken,
    pub fg_disabled: ColorToken,
    pub fg_on_accent: ColorToken,
    pub line_subtle: ColorToken,
    pub line_default: ColorToken,
    pub line_strong: ColorToken,
    pub line_focus: ColorToken,
    pub line_glass: ColorToken,
    pub specular_top: ColorToken,
    pub specular_hover: ColorToken,
    pub specular_pressed: ColorToken,
    pub accent: ColorToken,
    pub accent_hover: ColorToken,
    pub accent_active: ColorToken,
    pub accent_ink: ColorToken,
    pub accent_ink_hover: ColorToken,
    pub accent_tint: ColorToken,
    pub accent_line: ColorToken,
    pub ok: ColorToken,
    pub ok_bg: ColorToken,
    pub ok_line: ColorToken,
    pub warn: ColorToken,
    pub warn_bg: ColorToken,
    pub warn_line: ColorToken,
    pub danger: ColorToken,
    pub danger_bg: ColorToken,
    pub danger_hover_bg: ColorToken,
    pub danger_active_bg: ColorToken,
    pub danger_line: ColorToken,
    pub info: ColorToken,
    pub info_bg: ColorToken,
    pub info_line: ColorToken,
    pub violet: ColorToken,
    pub violet_bg: ColorToken,
    pub violet_line: ColorToken,
    pub pressed_pit_outer: ColorToken,
    pub pressed_pit_inner: ColorToken,
    pub glow_soft: &'static [ShadowSpec],
    pub glow_strong: &'static [ShadowSpec],
    pub glow_active: &'static [ShadowSpec],
    pub glow_header: &'static [ShadowSpec],
    pub danger_glow: &'static [ShadowSpec],
    pub danger_glow_active: &'static [ShadowSpec],
    pub shadow_sm: &'static [ShadowSpec],
    pub shadow_md: &'static [ShadowSpec],
    pub shadow_lg: &'static [ShadowSpec],
    pub shadow_pressed: &'static [ShadowSpec],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeSpec {
    pub id: &'static str,
    pub mode_name: &'static str,
    pub track: &'static str,
    pub geometry: GeometrySpec,
    pub material: MaterialSpec,
    pub motion: MotionSpec,
    pub palette: ModePalette,
}

pub const DENSITY_WORKSPACE: DensitySpec = DensitySpec {
    id: "workspace",
    text_display: 20.0,
    text_h1: 18.0,
    text_h2: 15.0,
    text_body: 14.0,
    text_ui: 13.0,
    text_meta: 12.0,
    ctl_h: 32.0,
    ctl_h_sm: 28.0,
    panel_pad: 16.0,
    row_pad_y: 10.0,
    gap: 16.0,
};

pub const FULCRUM_DOTA_DARK: ThemeSpec = ThemeSpec {
    id: "fulcrum-dota",
    mode_name: "dark",
    track: "companion",
    geometry: GeometrySpec {
        radius_xs: 0.0,
        radius_sm: 0.0,
        radius_md: 0.0,
        radius_lg: 0.0,
        radius_xl: 0.0,
        border_width: 1.0,
        panel_cap_height: 1.0,
    },
    material: MaterialSpec {
        uses_specular_top_rim: true,
        uses_ambient_glow: true,
        uses_pressed_pit: true,
        press_translate_y_px: 1.0,
        press_scale: 0.988,
        switch_press_stretch_px: 2.0,
        uses_spring_overshoot: true,
        optical_text_nudge_y: 0.50,
        backdrop_blur_px: 16.0,
        backdrop_saturate_pct: 135.0,
    },
    motion: MotionSpec {
        press_ms: 60,
        fast_ms: 120,
        normal_ms: 165,
        modal_in_ms: 190,
        modal_out_ms: 140,
        hover_rim_gain: 1.38,
    },
    palette: ModePalette {
        is_dark: true,
        bg_canvas: ColorToken::new(0x110c14, 1.000),
        bg_surface_1: ColorToken::new(0x17111a, 1.000),
        bg_surface_2: ColorToken::new(0x201824, 1.000),
        bg_surface_3: ColorToken::new(0x28151e, 1.000),
        bg_sunken: ColorToken::new(0x0d0a10, 1.000),
        bg_overlay: ColorToken::new(0x060408, 0.860),
        bg_input: ColorToken::new(0x0d0a10, 1.000),
        bg_hover: ColorToken::new(0xe6ba64, 0.140),
        bg_active: ColorToken::new(0x060408, 0.460),
        glass_canvas: ColorToken::new(0x110c14, 0.820),
        glass_panel: ColorToken::new(0x17111a, 0.880),
        glass_elevated: ColorToken::new(0x201824, 0.920),
        glass_header: ColorToken::new(0x28151e, 0.940),
        fg_primary: ColorToken::new(0xf5efe4, 1.000),
        fg_secondary: ColorToken::new(0xd0c1aa, 1.000),
        fg_muted: ColorToken::new(0xb2a495, 1.000),
        fg_disabled: ColorToken::new(0x756a62, 1.000),
        fg_on_accent: ColorToken::new(0x110c14, 1.000),
        line_subtle: ColorToken::new(0x735b3a, 0.550),
        line_default: ColorToken::new(0xb89352, 0.820),
        line_strong: ColorToken::new(0xe6ba64, 0.940),
        line_focus: ColorToken::new(0xf2c45a, 1.000),
        line_glass: ColorToken::new(0xb89352, 0.880),
        specular_top: ColorToken::new(0xe6ba64, 0.340),
        specular_hover: ColorToken::new(0xe6ba64, 0.469),
        specular_pressed: ColorToken::new(0xe6ba64, 0.109),
        accent: ColorToken::new(0xd8af60, 1.000),
        accent_hover: ColorToken::new(0xe6ba64, 1.000),
        accent_active: ColorToken::new(0xb89352, 1.000),
        accent_ink: ColorToken::new(0xf2c45a, 1.000),
        accent_ink_hover: ColorToken::new(0xfce083, 1.000),
        accent_tint: ColorToken::new(0x501b28, 0.940),
        accent_line: ColorToken::new(0xe6ba64, 0.940),
        ok: ColorToken::new(0x4ec976, 1.000),
        ok_bg: ColorToken::new(0x112118, 0.920),
        ok_line: ColorToken::new(0x358854, 0.850),
        warn: ColorToken::new(0xf2c45a, 1.000),
        warn_bg: ColorToken::new(0x41331f, 0.900),
        warn_line: ColorToken::new(0xb89352, 0.780),
        danger: ColorToken::new(0xf07c6b, 1.000),
        danger_bg: ColorToken::new(0x4a1c22, 0.900),
        danger_hover_bg: ColorToken::new(0x4a1c22, 0.240),
        danger_active_bg: ColorToken::new(0x1a0e14, 1.000),
        danger_line: ColorToken::new(0xc93b3b, 0.780),
        info: ColorToken::new(0x63cee8, 1.000),
        info_bg: ColorToken::new(0x132223, 0.900),
        info_line: ColorToken::new(0x487c82, 0.780),
        violet: ColorToken::new(0xc39aff, 1.000),
        violet_bg: ColorToken::new(0x28173a, 0.900),
        violet_line: ColorToken::new(0x8f5cc8, 0.820),
        pressed_pit_outer: ColorToken::new(0x020612, 0.420),
        pressed_pit_inner: ColorToken::new(0x020612, 0.280),
        glow_soft: &[
            ShadowSpec { color: ColorToken::new(0xf3c35a, 0.280), offset_x: 0.0, offset_y: 0.0, blur: 2.0, spread: 1.0, inset: false },
            ShadowSpec { color: ColorToken::new(0xd8af60, 0.180), offset_x: 0.0, offset_y: 0.0, blur: 12.0, spread: 0.0, inset: false },
        ],
        glow_strong: &[
            ShadowSpec { color: ColorToken::new(0xf3c35a, 0.400), offset_x: 0.0, offset_y: 0.0, blur: 2.0, spread: 1.0, inset: false },
            ShadowSpec { color: ColorToken::new(0xd8af60, 0.300), offset_x: 0.0, offset_y: 0.0, blur: 18.0, spread: 0.0, inset: false },
        ],
        glow_active: &[],
        glow_header: &[
            ShadowSpec { color: ColorToken::new(0x8f7144, 0.200), offset_x: 0.0, offset_y: 1.0, blur: 10.0, spread: 0.0, inset: false },
        ],
        danger_glow: &[
            ShadowSpec { color: ColorToken::new(0xf07c6b, 0.280), offset_x: 0.0, offset_y: 0.0, blur: 2.0, spread: 1.0, inset: false },
            ShadowSpec { color: ColorToken::new(0xf07c6b, 0.220), offset_x: 0.0, offset_y: 0.0, blur: 16.0, spread: 0.0, inset: false },
        ],
        danger_glow_active: &[],
        shadow_sm: &[
            ShadowSpec { color: ColorToken::new(0x08060c, 0.560), offset_x: 0.0, offset_y: 2.0, blur: 6.0, spread: 0.0, inset: false },
        ],
        shadow_md: &[
            ShadowSpec { color: ColorToken::new(0x08060c, 0.680), offset_x: 0.0, offset_y: 10.0, blur: 24.0, spread: -4.0, inset: false },
        ],
        shadow_lg: &[
            ShadowSpec { color: ColorToken::new(0x08060c, 0.780), offset_x: 0.0, offset_y: 18.0, blur: 38.0, spread: -6.0, inset: false },
        ],
        shadow_pressed: &[
            ShadowSpec { color: ColorToken::new(0x020612, 0.420), offset_x: 0.0, offset_y: 2.0, blur: 4.0, spread: 0.0, inset: true },
            ShadowSpec { color: ColorToken::new(0x020612, 0.280), offset_x: 0.0, offset_y: 1.0, blur: 1.0, spread: 0.0, inset: true },
        ],
    },
};

pub const FULCRUM_DOTA: ThemeSpec = FULCRUM_DOTA_DARK;
