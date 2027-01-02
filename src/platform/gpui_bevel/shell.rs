//! Outer Panorama armor shell, alpha-linked stage backdrop, 3D domed rivets & Catfood 2.0
//! specular top-rim molding overlay.
//!
//! Strictly NEVER paints an opaque solid black backplate so `LightGlass`, `Translucent`, and
//! click-through transparency profiles compose cleanly through DirectComposition.

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, px, size, AnyElement, Bounds,
    IntoElement, ParentElement, PathBuilder, Styled, Window,
};

use crate::platform::gpui_theme::{rgba_scaled, PanoramaTheme, OUTER_MOLDING_DIP};

/// Outer Panorama forged frame + alpha-linked dark plum-walnut timber / cold obsidian slate stage.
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
///   fine vertical wood silk grain, top dark-crimson velvet curtain diffused glow, and soft vignette.
/// - `DraftSlate`: pure Dota 2 Panorama cold obsidian slate with diagonal cool atmospheric mist wash
///   and dark slate vignette.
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
                window.paint_quad(fill(
                    Bounds::new(point(px(x0), px(y0)), size(px(w), px(h * 0.65))),
                    linear_gradient(
                        145.0,
                        linear_color_stop(rgba_scaled(0x21354842, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x121D2800, bg_a), 1.0),
                    ),
                ));
                window.paint_quad(fill(
                    Bounds::new(point(px(x0), px(y0)), size(px(w), px(h.min(180.0)))),
                    linear_gradient(
                        180.0,
                        linear_color_stop(rgba_scaled(0x2B425828, bg_a), 0.0),
                        linear_color_stop(rgba_scaled(0x0E131800, bg_a), 1.0),
                    ),
                ));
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

            let curtain_h = h.min(165.0);
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(curtain_h))),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgba_scaled(0x4A1725A8, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x3A141E00, bg_a), 1.0),
                ),
            ));
            let lamp_h = h.min(118.0);
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(lamp_h))),
                linear_gradient(
                    180.0,
                    linear_color_stop(rgba_scaled(0x78243642, bg_a), 0.0),
                    linear_color_stop(rgba_scaled(0x78243600, bg_a), 1.0),
                ),
            ));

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

    let rd = diameter + 0.8;
    let mut socket = fill(
        Bounds::new(point(px(cx - rd * 0.5), px(cy - rd * 0.5)), size(px(rd), px(rd))),
        theme.rivet_socket,
    );
    socket.corner_radii = (rd * 0.5).into();
    window.paint_quad(socket);

    let mut collar = fill(
        Bounds::new(point(px(cx - r), px(cy - r)), size(px(diameter), px(diameter))),
        theme.rivet_ring,
    );
    collar.corner_radii = r.into();
    window.paint_quad(collar);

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

/// Paints paired 3D domed rivets vertically centered on the left & right flanks.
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

/// Paints the 3-layer forged outer shell molding with Catfood 2.0 1px specular top rim +
/// 4 riveted corner brackets, alpha-scaled by `border_alpha`.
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

            // Layer 2: Directional brass / steel frame at [1..w-1, 1..h-1]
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

            // Layer 3: Inner 1px recessed groove + Catfood 2.0 optical specular top rim
            if w > 6.0 && h > 6.0 {
                let top_inner_col = if theme.catfood.material.uses_specular_top_rim {
                    theme.specular_top
                } else {
                    theme.frame_inner_groove
                };
                window.paint_quad(fill(
                    Bounds::new(point(px(x0 + 2.0), px(y0 + 2.0)), size(px(w - 4.0), px(1.0))),
                    top_inner_col,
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

            // 4 Forged Corner Brackets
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
