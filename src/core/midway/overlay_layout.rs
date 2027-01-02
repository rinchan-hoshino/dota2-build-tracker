//! Cross-platform pure DIP layout calculations for Window 1 in-game Midway D2D overlays.
//! Shared between `src/platform/midway_overlay.rs` (Windows Direct2D) and headless verification tests.

use crate::core::midway::pregame::OverlayDipRect;

/// Compact hero-pick badge text that fits cleanly inside a `48..52 DIP` portrait slot
/// without overlapping neighboring portraits or the `STRENGTH / UNIVERSAL` group headers.
/// Examples: `#1 +12%`, `#2 +2.5%`, `#5 -1.2%`.
pub fn compact_hero_pick_badge_text(rank: u8, score_delta: f32) -> String {
    if score_delta.abs() >= 9.95 {
        format!("#{rank} {:+.0}%", score_delta)
    } else {
        format!("#{rank} {:+.1}%", score_delta)
    }
}

/// Hero-pick portrait rank badge anchored strictly **inside** the bottom edge of the portrait slot
/// (`bottom = slot.bottom - 2.0`, `height = 16.0`, `width <= 52.0 DIP`), ensuring 0% occlusion
/// of the `STRENGTH / AGILITY / INTELLIGENCE / UNIVERSAL` headers (`y ≈ [835..854]` at 1080p)
/// and clean separation from adjacent portrait slots.
pub fn hero_pick_badge_rect(
    slot: OverlayDipRect,
    desired_w: f32,
    screen_w: f32,
) -> OverlayDipRect {
    let pill_h = 16.0_f32.min((slot.height() - 4.0).max(12.0));
    let max_w = (slot.width() - 2.0).max(28.0);
    let min_w = 28.0_f32.min(max_w);
    let pill_w = desired_w.clamp(min_w, max_w);
    let cx = (slot.left + slot.right) * 0.5;
    let left = (cx - pill_w * 0.5).clamp(4.0, (screen_w - pill_w - 4.0).max(4.0));
    let bottom = (slot.bottom - 2.0).max(slot.top + pill_h);
    OverlayDipRect::new(left, bottom - pill_h, left + pill_w, bottom)
}

/// Reroll action pill (`REROLL XXg`) positioned flush right of the Re-roll Shop button frame,
/// sharing its exact vertical center (`cy = 0.8185 * h_dip`, height `23.0 DIP`),
/// and safely clamped inside `w_dip - 4.0`.
pub fn reroll_badge_rect(
    button_outer: OverlayDipRect,
    badge_w: f32,
    screen_w: f32,
) -> OverlayDipRect {
    let badge_h = 23.0_f32;
    let cy = (button_outer.top + button_outer.bottom) * 0.5;
    let w = badge_w.clamp(56.0, 160.0);
    let left = (button_outer.right + 6.0).clamp(4.0, (screen_w - w - 4.0).max(4.0));
    let right = (left + w).min((screen_w - 4.0).max(left + 24.0));
    let top = (cy - badge_h * 0.5).max(4.0);
    OverlayDipRect::new(left, top, right, top + badge_h)
}

/// Visitor / Boss reward winner card (`BEST` / `LEAVE`) anchored inside the top card header zone
/// strictly **above** the circular trinket icon (`y = [367..433]` at 1080p) and below the modal title:
/// shifts upward to `anchor_y - 128.0` and clamps `top` inside `[0.285 * h_dip .. 0.306 * h_dip]`
/// (1080p `top ∈ [308..330]`, `bottom ∈ [352..374]`, clearing the circular icon).
pub fn reward_winner_card_rect(
    cx: f32,
    anchor_y: f32,
    card_w: f32,
    card_h: f32,
    w_dip: f32,
    h_dip: f32,
) -> OverlayDipRect {
    let left = (cx - card_w * 0.5).clamp(8.0, (w_dip - card_w - 8.0).max(8.0));
    let min_top = (h_dip * 0.285).max(8.0);
    let max_top = ((h_dip * 0.336) - card_h).max(min_top);
    let top = (anchor_y - 128.0).clamp(min_top, max_top);
    OverlayDipRect::new(left, top, left + card_w, top + card_h)
}

/// Visitor / Boss reward non-winning pill anchored in the same safe top-bar band above the
/// circular trinket icon (`top` clamped inside `[0.292 * h_dip .. 0.330 * h_dip]`).
pub fn reward_loser_pill_rect(
    cx: f32,
    anchor_y: f32,
    pill_w: f32,
    pill_h: f32,
    w_dip: f32,
    h_dip: f32,
) -> OverlayDipRect {
    let left = (cx - pill_w * 0.5).clamp(8.0, (w_dip - pill_w - 8.0).max(8.0));
    let min_top = (h_dip * 0.292).max(8.0);
    let max_top = ((h_dip * 0.336) - pill_h).max(min_top);
    let top = (anchor_y - 118.0).clamp(min_top, max_top);
    OverlayDipRect::new(left, top, left + pill_w, top + pill_h)
}

/// 3×3 socket-picker single-gear badge (`UpgradeSocket` / `CleanseSocket` / `ReplaceSocket`)
/// anchored directly **below** the target socket gear inside the target cell's interior
/// (`top = (gear.bottom + 2.0).min(cell.bottom - pill_h - 2.0)`), horizontally clamped strictly
/// inside `[cell.left + 4.0 .. cell.right - 4.0]`.
///
/// Guarantees:
/// - Never crosses above `cell.top` into the upper row of the 3×3 grid.
/// - Stays clear of Dota 2 native hover tooltips popping up above the socket gear.
pub fn socket_picker_gear_badge_rect(
    gear: OverlayDipRect,
    cell: OverlayDipRect,
    desired_w: f32,
    screen_w: f32,
) -> OverlayDipRect {
    let pill_h = 17.0_f32.min((cell.height() - 4.0).max(12.0));
    let cell_min_l = (cell.left + 4.0).max(4.0);
    let cell_max_r = (cell.right - 4.0).min((screen_w - 4.0).max(cell_min_l + 24.0));
    let max_w = (cell_max_r - cell_min_l).max(24.0);
    let w = desired_w.clamp(44.0, max_w);
    let cx = (gear.left + gear.right) * 0.5;
    let left = (cx - w * 0.5).clamp(cell_min_l, (cell_max_r - w).max(cell_min_l));
    let top = (gear.bottom + 2.0)
        .min((cell.bottom - pill_h - 2.0).max(cell.top + 2.0))
        .max(cell.top + 2.0);
    OverlayDipRect::new(left, top, left + w, top + pill_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hero_pick_badge_stays_inside_portrait_and_clears_attr_header() {
        // EN 1080p slot: x = 19.5, y = 865.0, w = 48.0, h = 80.0
        let slot = OverlayDipRect::new(19.5, 865.0, 67.5, 945.0);
        let badge = hero_pick_badge_rect(slot, 64.0, 1920.0);
        // Header row is y = [835..854]
        assert!(badge.top >= slot.top, "badge must be inside portrait, not above header");
        assert!(badge.bottom <= slot.bottom);
        assert!(badge.left >= slot.left && badge.right <= slot.right, "badge must never overhang adjacent portraits");
        assert!(badge.width() <= slot.width() - 2.0 + 0.01);
    }

    #[test]
    fn reward_badges_stay_above_circular_icon_at_1080p() {
        // Circular icon is y = [367..433] at 1080p
        let win = reward_winner_card_rect(640.0, 460.0, 200.0, 44.0, 1920.0, 1080.0);
        let lose = reward_loser_pill_rect(960.0, 460.0, 140.0, 24.0, 1920.0, 1080.0);
        assert!(win.bottom <= 365.0, "winner card bottom={} must clear icon top 367", win.bottom);
        assert!(lose.bottom <= 365.0, "loser pill bottom={} must clear icon top 367", lose.bottom);
    }

    #[test]
    fn socket_picker_gear_badge_stays_strictly_inside_target_cell() {
        let cell = OverlayDipRect::new(903.0, 783.0, 1201.0, 841.0);
        let gear = OverlayDipRect::new(976.0, 797.0, 1016.0, 827.0);
        let pill = socket_picker_gear_badge_rect(gear, cell, 118.0, 1920.0);
        assert!(pill.top >= cell.top, "must never cross above cell top");
        assert!(pill.bottom <= cell.bottom, "must never cross below cell bottom");
        assert!(pill.left >= cell.left && pill.right <= cell.right);
    }
}
