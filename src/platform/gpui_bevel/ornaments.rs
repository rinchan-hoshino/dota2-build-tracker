//! Panorama tactical ornaments, recipe connectors, scrollbars, fading hairlines,
//! circular bronze-gear augment medallions & faceted win-rate energy bars.

use std::sync::Arc;

use gpui::{
    canvas, div, fill, img, linear_color_stop, linear_gradient, point, px, size, AnyElement,
    Bounds, Hsla, Image, IntoElement, ObjectFit, ParentElement, PathBuilder, ScrollHandle, Styled,
    StyledImage,
};

use crate::platform::gpui_bevel::icons::diamond_emblem;
use crate::platform::gpui_theme::{hex_alpha, rgba_scaled, PanoramaTheme};

/// Tarnished-brass focus pointer bridge connecting the focused kit slot into the sunken recipe well.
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

/// Paints orthogonal tarnished-brass recipe tree connectors branching from the parent stem into
/// `card_count` (`1..=4`) evenly spaced component cards beneath (`px=8`, `gap=8`).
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

/// Subtle Panorama scrollbar rail overlaid on the right edge of overflowing scroll containers.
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

/// Horizontally fading `1px` antique-copper (Midway) or dark-steel (Draft) hairline separator.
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

/// Authentic Dota 2 Midway circular augment medallion (`26×26 DIP` default).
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

/// Faceted gemstone Radiant-vs-Dire win-rate energy trough (`10.0 DIP` high) for Mode 1 Draft BP.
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

            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(w), px(h))),
                hex_alpha(0x05080C, ca),
            ));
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

            window.paint_quad(fill(
                Bounds::new(point(px(ix), px(iy)), size(px(rad_w), px(upper_h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0x1C6B44, ca), 0.0),
                    linear_color_stop(hex_alpha(0x3BD07E, ca), 1.0),
                ),
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(ix), px(iy + upper_h)), size(px(rad_w), px(lower_h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0x103E27, ca), 0.0),
                    linear_color_stop(hex_alpha(0x1D6E46, ca), 1.0),
                ),
            ));
            window.paint_quad(fill(
                Bounds::new(point(px(ix), px(iy)), size(px(rad_w), px(1.0))),
                linear_gradient(
                    90.0,
                    linear_color_stop(rgba_scaled(0x7CF5B455, ca), 0.0),
                    linear_color_stop(rgba_scaled(0xA8FFD099, ca), 1.0),
                ),
            ));

            window.paint_quad(fill(
                Bounds::new(point(px(split_x), px(iy)), size(px(dire_w), px(upper_h))),
                linear_gradient(
                    90.0,
                    linear_color_stop(hex_alpha(0xD8483D, ca), 0.0),
                    linear_color_stop(hex_alpha(0x78211C, ca), 1.0),
                ),
            ));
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
            window.paint_quad(fill(
                Bounds::new(point(px(split_x), px(iy)), size(px(dire_w), px(1.0))),
                linear_gradient(
                    90.0,
                    linear_color_stop(rgba_scaled(0xFF968AA8, ca), 0.0),
                    linear_color_stop(rgba_scaled(0xFF7B6E44, ca), 1.0),
                ),
            ));

            window.paint_quad(fill(
                Bounds::new(point(px(split_x - 0.5), px(iy)), size(px(1.0), px(ih))),
                rgba_scaled(0x05080CE0, ba),
            ));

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
