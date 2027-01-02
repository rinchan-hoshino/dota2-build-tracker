//! Unified Catfood 2.0 × Dota 2 Panorama GPUI controls, shell framing, vector icons & ornaments.
//!
//! Modularized from the legacy 2,914-line `gpui_bevel.rs` monolith into 4 focused sub-modules:
//! - `controls`: Catfood 2.0 token-bound interactive controls (`panorama_bevel_control`,
//!   `theater_plaque_control`, `panorama_inline_expand_slot/row`) with 1px specular top rim,
//!   restrained ambient hover glow, pressed pit shadow, and release-inside-hitbox semantics.
//! - `shell`: Outer forged brass / cold-slate armor shell, alpha-linked stage backdrop, and
//!   3D domed rivets (`panorama_armor_shell`, `wood_stage_backdrop`, `outer_shell_molding_overlay`).
//! - `icons`: Zero-emoji crisp GPUI `canvas` vector icons & badges (`topbar_icon`, `star_icon`,
//!   `double_gold_coins`, `fold_chevron_icon`, `ban_diagonal_slash_overlay`, etc.).
//! - `ornaments`: Tactical ornaments & indicators (`focus_slot_bridge`,
//!   `orthogonal_recipe_tree_connectors`, `panorama_scrollbar_indicator`, `fading_hairline_divider`,
//!   `circular_augment_medallion`, `faceted_gem_winrate_bar`).

#![allow(dead_code)]

pub mod controls;
pub mod icons;
pub mod ornaments;
pub mod shell;

pub use controls::{
    panorama_bevel_control, panorama_inline_expand_row, panorama_inline_expand_slot,
    scalloped_theater_plaque_bg, theater_plaque_control, BevelSpec, BevelTone,
    ExternalControlState,
};
pub use icons::{
    antique_corner_badge, ban_diagonal_slash_overlay, ban_empty_icon, checkmark_icon, chevron_icon,
    copy_icon, cycle_arrow_icon, diamond_emblem, diamond_mark, double_gold_coins,
    fold_chevron_icon, gear_icon, stage_shield_icon, star_icon, topbar_icon, ChevronDir,
    TopbarIcon,
};
pub use ornaments::{
    circular_augment_medallion, faceted_gem_winrate_bar, fading_hairline_divider,
    focus_slot_bridge, orthogonal_recipe_tree_connectors, panorama_scrollbar_indicator,
};
pub use shell::{
    outer_shell_molding_overlay, paint_domed_rivet, panorama_armor_shell, side_rivets_overlay,
    top_corner_rivets_overlay, wood_stage_backdrop,
};
