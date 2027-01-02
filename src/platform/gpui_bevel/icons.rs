//! Crisp GPUI `canvas` vector icons & tactical badges (Zero Emoji).

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, rgb, rgba, size, AnyElement,
    Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled,
};

use crate::platform::gpui_theme::{hex_alpha, rgba_scaled, PanoramaTheme};

/// Authentic Dota 2 double-stacked metallic gold coins emblem.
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

            let mut front = PathBuilder::stroke(px(1.25));
            front.move_to(point(px(x0 + w * 0.36), px(y0 + h * 0.34)));
            front.line_to(point(px(x0 + w * 0.84), px(y0 + h * 0.34)));
            front.line_to(point(px(x0 + w * 0.84), px(y0 + h * 0.86)));
            front.line_to(point(px(x0 + w * 0.36), px(y0 + h * 0.86)));
            front.line_to(point(px(x0 + w * 0.36), px(y0 + h * 0.34)));
            if let Ok(path) = front.build() {
                window.paint_path(path, color);
            }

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

/// Dota 2 native Panorama banned portrait overlay.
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

            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(h))),
                rgba_scaled(0x070B118A, ca),
            ));

            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0 + h - 1.5)), size(px(w), px(1.5))),
                hex_alpha(0xB53832, ba),
            ));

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

/// Twin opposing circular refresh/cycle arrows with tangent arrowheads.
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
