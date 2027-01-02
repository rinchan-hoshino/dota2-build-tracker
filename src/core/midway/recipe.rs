use crate::core::i18n::{tr, Language, UiKey};
use crate::core::midway::data::{ItemCategory, MidwayDb};
use std::collections::{BTreeMap, HashSet};

/// One node in an inline collapsible craft tree for an item or antique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftNode {
    pub item_id: String,
    pub zh: String,
    pub icon_id: u16,
    pub cost: i32,
    pub owned: bool,
    pub is_recipe_scroll: bool,
    pub children: Vec<CraftNode>,
}

/// Complete resolved crafting plan for one target item against the current bag & gold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CraftTree {
    pub item_id: String,
    pub variant_index: usize,
    pub variant_count: usize,
    pub total_cost: i32,
    pub remaining_gold_needed: i32,
    /// True if player already owns the finished item.
    pub completed: bool,
    /// True if all sub-components are already in the bag (only recipe scroll or shop antique roll left).
    pub components_ready: bool,
    /// True if this is an Antique (`ExcludeInCraftables`) whose components are ready -> remind player to hold gold and wait for shop roll.
    pub antique_wait_shop_roll: bool,
    /// Direct & leaf missing component IDs (deduplicated count map: item_id -> missing qty).
    pub missing_parts: BTreeMap<String, usize>,
    /// All intermediate + leaf missing component IDs across all tied-minimum-cost variants (for shop slot highlighting).
    pub missing_any_ids: HashSet<String>,
    /// All unowned intermediate recipe item IDs across all tied-minimum-cost variants
    /// (for shop column-header, craft-strip, and LTO `intermediate_finished` matching).
    pub intermediate_ids: HashSet<String>,
    /// Root craft node for UI collapsible rendering.
    pub root: CraftNode,
}

/// Archetype & hero context for multi-branch craft tree disambiguation (Fix 1).
#[derive(Debug, Clone, Copy)]
pub struct BranchPreference<'a> {
    pub hero_npc: &'a str,
    pub arch_id: &'a str,
}

/// Compute remaining gold & missing leaf components for `item_id` using a mutable bag snapshot.
/// For multi-recipe items, selects the variant with the lowest remaining gold cost unless `forced_variant` is provided.
pub fn resolve_craft_tree(
    db: &MidwayDb,
    item_id: &str,
    bag: &[String],
    forced_variant: Option<usize>,
) -> Option<CraftTree> {
    resolve_craft_tree_inner(db, item_id, bag, forced_variant, None, None)
}

/// Shop-aware craft tree resolver (Fix 11): when `shop_available` is provided, every multi-recipe
/// node (`item_dc_vambrace`, `item_power_treads`, `item_dc_apex`, `item_dc_trident`, and recursive
/// parents such as `item_treads_of_ermacor`) picks ONE single winning branch instead of unioning
/// mutually exclusive branches—preferring lowest remaining gold against `bag`, then highest match
/// score against `shop_available` (intermediate items weighted 10, leaf parts weighted 1), then
/// deterministic variant index. Guarantees two mutually exclusive branches are NEVER highlighted
/// simultaneously in the same shop while still catching whichever single branch appears.
pub fn resolve_craft_tree_for_shop(
    db: &MidwayDb,
    item_id: &str,
    bag: &[String],
    forced_variant: Option<usize>,
    shop_available: &HashSet<String>,
) -> Option<CraftTree> {
    resolve_craft_tree_inner(db, item_id, bag, forced_variant, Some(shop_available), None)
}

/// Shop- and archetype-aware craft tree resolver:
/// 1. Owned exclusive components ALWAYS win via strictly lower `rem_cost` (never wastes bag items).
/// 2. When equal-tier branches tie on `rem_cost` (no exclusive branch part owned), ranks branches
///    by `effective_cost = rem_cost - archetype_affinity_gold_bonus` (derived from `lto_stats` /
///    `item_stats` win-rate delta at `25g/pp` clamped to `±350g`, falling back to hero `primary_attr`
///    `+200g / -200g / 0g` for universal heroes) so off-build LTO discounts never hijack branch choice.
/// 3. Ties on `effective_cost` break by `shop_branch_match_score`, then deterministic variant index.
pub fn resolve_craft_tree_for_shop_with_pref(
    db: &MidwayDb,
    item_id: &str,
    bag: &[String],
    forced_variant: Option<usize>,
    shop_available: &HashSet<String>,
    branch_pref: BranchPreference<'_>,
) -> Option<CraftTree> {
    resolve_craft_tree_inner(
        db,
        item_id,
        bag,
        forced_variant,
        Some(shop_available),
        Some(branch_pref),
    )
}

fn item_attr_tag(item_id: &str) -> Option<&'static str> {
    match item_id {
        "item_wraith_band"
        | "item_slippers"
        | "item_boots_of_elves"
        | "item_band_of_elvenskin"
        | "item_blade_of_alacrity"
        | "item_eagle"
        | "item_yasha" => Some("agi"),
        "item_bracer"
        | "item_gauntlets"
        | "item_belt_of_strength"
        | "item_ogre_axe"
        | "item_reaver"
        | "item_sange" => Some("str"),
        "item_null_talisman"
        | "item_mantle"
        | "item_robe"
        | "item_staff_of_wizardry"
        | "item_mystic_staff"
        | "item_kaya" => Some("int"),
        _ => None,
    }
}

/// Equivalent gold affinity bonus (`±350g`) for one candidate recipe branch of a multi-recipe item.
/// Evaluates only parts that distinguish this branch from sibling recipes (not shared by all recipes).
fn branch_affinity_gold_bonus(
    db: &MidwayDb,
    pref: BranchPreference<'_>,
    all_recipes: &[Vec<String>],
    recipe: &[String],
) -> i32 {
    if all_recipes.len() <= 1 {
        return 0;
    }
    let primary_attr = crate::core::midway::data::hero_primary_attr(pref.hero_npc);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut bonus_sum = 0i32;
    let mut counted = 0i32;

    for part_id in recipe {
        if !seen.insert(part_id.as_str()) {
            continue;
        }
        // Skip parts shared across every sibling recipe (e.g. boots/gloves in Power Treads, vambrace in Apex).
        let in_all = all_recipes
            .iter()
            .all(|r| r.iter().any(|x| x == part_id));
        if in_all {
            continue;
        }
        let stat_delta_pp = db
            .arch_lto_delta(pref.hero_npc, pref.arch_id, part_id)
            .or_else(|| {
                db.arch_item_stat(pref.hero_npc, pref.arch_id, part_id)
                    .filter(|st| st.miss_eff_n > 0 && st.miss_drop.is_finite())
                    .map(|st| st.miss_drop * 100.0)
            });
        let part_bonus = if let Some(delta_pp) = stat_delta_pp {
            (delta_pp * 25.0).round().clamp(-350.0, 350.0) as i32
        } else if let Some(it_attr) = item_attr_tag(part_id) {
            if primary_attr == "uni" {
                0
            } else if it_attr == primary_attr {
                200
            } else {
                -200
            }
        } else {
            0
        };
        bonus_sum += part_bonus;
        counted += 1;
    }

    if counted > 1 {
        (bonus_sum / counted).clamp(-350, 350)
    } else {
        bonus_sum.clamp(-350, 350)
    }
}

/// Items whose active ability freely toggles STR/AGI/INT once crafted, so all attribute
/// crafting branches yield the exact same terminal item and carry zero attribute-affinity bias.
#[inline]
fn is_free_attribute_toggle_item(item_id: &str) -> bool {
    matches!(
        item_id,
        "item_power_treads" | "item_dc_vambrace" | "item_dc_apex"
    )
}

fn shop_branch_match_score(
    avail: &HashSet<String>,
    inter_ids: &HashSet<String>,
    missing_any: &HashSet<String>,
) -> i32 {
    let mut score = 0i32;
    for id in inter_ids {
        if avail.contains(id) {
            score += 10;
        }
    }
    for id in missing_any {
        if avail.contains(id) {
            score += 1;
        }
    }
    score
}

/// True when `item_id` has already been upgraded into a strictly higher-cost item currently in `bag`
/// (e.g. `item_echo_sabre` -> `item_harpoon`, `item_lesser_crit` -> `item_greater_crit`,
/// `item_orchid` -> `item_bloodthorn`, `item_blink` -> `item_overwhelming_blink`).
fn is_upgraded_in_bag(db: &MidwayDb, item_id: &str, bag: &[String]) -> bool {
    let Some(it) = db.item(item_id) else {
        return false;
    };
    if it.recipes.is_empty() && !it.is_boots && it.cost < 2000 {
        return false;
    }
    bag.iter().any(|b| {
        if b == item_id {
            return false;
        }
        db.item(b)
            .is_some_and(|bag_it| bag_it.cost > it.cost && db.is_component_of(item_id, b))
    })
}

fn resolve_craft_tree_inner(
    db: &MidwayDb,
    item_id: &str,
    bag: &[String],
    forced_variant: Option<usize>,
    shop_available: Option<&HashSet<String>>,
    branch_pref: Option<BranchPreference<'_>>,
) -> Option<CraftTree> {
    let it = db.item(item_id)?;
    let variant_count = it.recipes.len().max(1);

    // Already completed in bag (either exact item or upgraded into a higher-tier item)?
    if bag.iter().any(|b| b == item_id) || is_upgraded_in_bag(db, item_id, bag) {
        return Some(CraftTree {
            item_id: it.id.clone(),
            variant_index: 0,
            variant_count,
            total_cost: it.cost,
            remaining_gold_needed: 0,
            completed: true,
            components_ready: true,
            antique_wait_shop_roll: false,
            missing_parts: BTreeMap::new(),
            missing_any_ids: HashSet::new(),
            intermediate_ids: HashSet::new(),
            root: CraftNode {
                item_id: it.id.clone(),
                zh: it.zh.clone(),
                icon_id: it.icon_id,
                cost: it.cost,
                owned: true,
                is_recipe_scroll: false,
                children: Vec::new(),
            },
        });
    }

    if it.recipes.is_empty() || it.recipes[0].is_empty() {
        let mut missing_parts = BTreeMap::new();
        missing_parts.insert(it.id.clone(), 1);
        let mut missing_any_ids = HashSet::new();
        missing_any_ids.insert(it.id.clone());
        return Some(CraftTree {
            item_id: it.id.clone(),
            variant_index: 0,
            variant_count: 1,
            total_cost: it.cost,
            remaining_gold_needed: it.cost,
            completed: false,
            components_ready: false,
            antique_wait_shop_roll: false,
            missing_parts,
            missing_any_ids,
            intermediate_ids: HashSet::new(),
            root: CraftNode {
                item_id: it.id.clone(),
                zh: it.zh.clone(),
                icon_id: it.icon_id,
                cost: it.cost,
                owned: false,
                is_recipe_scroll: false,
                children: Vec::new(),
            },
        });
    }

    let candidate_indices: Vec<usize> = match forced_variant {
        Some(idx) if idx < it.recipes.len() => vec![idx],
        _ => (0..it.recipes.len()).collect(),
    };

    #[allow(clippy::type_complexity)]
    let mut best: Option<(
        i32, // rem_cost (owned exclusive parts strictly win first)
        i32, // effective_cost = rem_cost - affinity_bonus
        i32, // shop_branch_match_score
        usize,
        CraftNode,
        BTreeMap<String, usize>,
        HashSet<String>,
        HashSet<String>,
    )> = None;

    for v_idx in candidate_indices {
        let mut bag_rem = bag.to_vec();
        let mut missing_leaves: BTreeMap<String, usize> = BTreeMap::new();
        let mut missing_any: HashSet<String> = HashSet::new();
        let mut inter_ids: HashSet<String> = HashSet::new();
        let mut children = Vec::new();
        let mut rem_cost = it.recipe_cost;

        for part_id in &it.recipes[v_idx] {
            let (c, node) = build_node_inner(
                db,
                part_id,
                &mut bag_rem,
                &mut missing_leaves,
                &mut missing_any,
                &mut inter_ids,
                shop_available,
                branch_pref,
            );
            rem_cost += c;
            children.push(node);
        }

        if it.recipe_cost > 0 {
            children.push(CraftNode {
                item_id: format!("recipe:{}", it.id),
                zh: tr(Language::ZhCn, UiKey::MidwayRecipeScroll).to_string(),
                icon_id: crate::core::midway::data::RECIPE_SCROLL_ICON_ID,
                cost: it.recipe_cost,
                owned: false,
                is_recipe_scroll: true,
                children: Vec::new(),
            });
        }

        let root = CraftNode {
            item_id: it.id.clone(),
            zh: it.zh.clone(),
            icon_id: it.icon_id,
            cost: it.cost,
            owned: false,
            is_recipe_scroll: false,
            children,
        };
        let affinity_bonus = if is_free_attribute_toggle_item(&it.id) {
            // Free-toggle items (Power Treads, Vambrace, Apex) switch STR/AGI/INT freely once
            // crafted, so all attribute branches yield the exact same terminal item.
            0
        } else {
            branch_pref
                .map(|pref| branch_affinity_gold_bonus(db, pref, &it.recipes, &it.recipes[v_idx]))
                .unwrap_or(0)
        };
        let eff_cost = rem_cost - affinity_bonus;
        let match_score = shop_available
            .map(|av| shop_branch_match_score(av, &inter_ids, &missing_any))
            .unwrap_or(0);

        match &mut best {
            None => {
                best = Some((
                    rem_cost,
                    eff_cost,
                    match_score,
                    v_idx,
                    root,
                    missing_leaves,
                    missing_any,
                    inter_ids,
                ));
            }
            Some(b) if rem_cost < b.0 || (rem_cost == b.0 && eff_cost < b.1) => {
                *b = (
                    rem_cost,
                    eff_cost,
                    match_score,
                    v_idx,
                    root,
                    missing_leaves,
                    missing_any,
                    inter_ids,
                );
            }
            Some(b) if rem_cost == b.0 && eff_cost == b.1 => {
                if shop_available.is_some() {
                    if match_score > b.2 {
                        *b = (
                            rem_cost,
                            eff_cost,
                            match_score,
                            v_idx,
                            root,
                            missing_leaves,
                            missing_any,
                            inter_ids,
                        );
                    }
                } else {
                    b.6.extend(missing_any);
                    b.7.extend(inter_ids);
                }
            }
            _ => {}
        }
    }

    let (rem_cost, _eff, _score, v_idx, root, missing_parts, missing_any_ids, intermediate_ids) = best?;
    let components_ready = missing_parts.is_empty();
    let antique_wait_shop_roll =
        components_ready && it.category == ItemCategory::Antique;

    Some(CraftTree {
        item_id: it.id.clone(),
        variant_index: v_idx,
        variant_count,
        total_cost: it.cost,
        remaining_gold_needed: rem_cost,
        completed: false,
        components_ready,
        antique_wait_shop_roll,
        missing_parts,
        missing_any_ids,
        intermediate_ids,
        root,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_node_inner(
    db: &MidwayDb,
    item_id: &str,
    bag: &mut Vec<String>,
    missing_leaves: &mut BTreeMap<String, usize>,
    missing_any: &mut HashSet<String>,
    intermediate_ids: &mut HashSet<String>,
    shop_available: Option<&HashSet<String>>,
    branch_pref: Option<BranchPreference<'_>>,
) -> (i32, CraftNode) {
    let it = db.item(item_id);
    let zh = it.map(|i| i.zh.clone()).unwrap_or_else(|| item_id.to_string());
    let icon_id = it.map(|i| i.icon_id).unwrap_or(0);
    let cost = it.map(|i| i.cost).unwrap_or(0);

    // Owned in bag -> consume one instance and stop descending.
    if let Some(pos) = bag.iter().position(|b| b == item_id) {
        bag.swap_remove(pos);
        return (
            0,
            CraftNode {
                item_id: item_id.to_string(),
                zh,
                icon_id,
                cost,
                owned: true,
                is_recipe_scroll: false,
                children: Vec::new(),
            },
        );
    }

    missing_any.insert(item_id.to_string());

    let Some(item) = it else {
        *missing_leaves.entry(item_id.to_string()).or_insert(0) += 1;
        return (
            0,
            CraftNode {
                item_id: item_id.to_string(),
                zh,
                icon_id,
                cost: 0,
                owned: false,
                is_recipe_scroll: false,
                children: Vec::new(),
            },
        );
    };

    if item.recipes.is_empty() || item.recipes[0].is_empty() {
        *missing_leaves.entry(item.id.clone()).or_insert(0) += 1;
        return (
            item.cost,
            CraftNode {
                item_id: item.id.clone(),
                zh,
                icon_id,
                cost: item.cost,
                owned: false,
                is_recipe_scroll: false,
                children: Vec::new(),
            },
        );
    }

    // Unowned composite component -> record as an active intermediate recipe item.
    intermediate_ids.insert(item.id.clone());

    // Choose cheapest sub-variant against current bag; when `branch_pref` / `shop_available` is
    // provided, rank equal-cost branches by archetype affinity (`effective_cost`) then shop match
    // score so mutually exclusive branches are never highlighted simultaneously and off-build LTOs
    // never hijack branch selection.
    #[allow(clippy::type_complexity)]
    let mut best: Option<(
        i32, // sub_cost
        i32, // eff_cost = sub_cost - affinity_bonus
        i32, // match_score
        Vec<String>,
        Vec<CraftNode>,
        BTreeMap<String, usize>,
        HashSet<String>,
        HashSet<String>,
    )> = None;

    for recipe in &item.recipes {
        let mut sub_bag = bag.clone();
        let mut sub_leaves = BTreeMap::new();
        let mut sub_any = HashSet::new();
        let mut sub_inter = HashSet::new();
        let mut children = Vec::new();
        let mut sub_cost = item.recipe_cost;

        for p in recipe {
            let (c, node) = build_node_inner(
                db,
                p,
                &mut sub_bag,
                &mut sub_leaves,
                &mut sub_any,
                &mut sub_inter,
                shop_available,
                branch_pref,
            );
            sub_cost += c;
            children.push(node);
        }

        if item.recipe_cost > 0 {
            children.push(CraftNode {
                item_id: format!("recipe:{}", item.id),
                zh: tr(Language::ZhCn, UiKey::MidwayRecipeScroll).to_string(),
                icon_id: crate::core::midway::data::RECIPE_SCROLL_ICON_ID,
                cost: item.recipe_cost,
                owned: false,
                is_recipe_scroll: true,
                children: Vec::new(),
            });
        }
        let affinity_bonus = if is_free_attribute_toggle_item(&item.id) {
            0
        } else {
            branch_pref
                .map(|pref| branch_affinity_gold_bonus(db, pref, &item.recipes, recipe))
                .unwrap_or(0)
        };
        let eff_cost = sub_cost - affinity_bonus;
        let match_score = shop_available
            .map(|av| shop_branch_match_score(av, &sub_inter, &sub_any))
            .unwrap_or(0);

        match &mut best {
            None => {
                best = Some((
                    sub_cost,
                    eff_cost,
                    match_score,
                    sub_bag,
                    children,
                    sub_leaves,
                    sub_any,
                    sub_inter,
                ));
            }
            Some(b) if sub_cost < b.0 || (sub_cost == b.0 && eff_cost < b.1) => {
                *b = (
                    sub_cost,
                    eff_cost,
                    match_score,
                    sub_bag,
                    children,
                    sub_leaves,
                    sub_any,
                    sub_inter,
                );
            }
            Some(b) if sub_cost == b.0 && eff_cost == b.1 => {
                if shop_available.is_some() {
                    if match_score > b.2 {
                        *b = (
                            sub_cost,
                            eff_cost,
                            match_score,
                            sub_bag,
                            children,
                            sub_leaves,
                            sub_any,
                            sub_inter,
                        );
                    }
                } else {
                    b.6.extend(sub_any);
                    b.7.extend(sub_inter);
                }
            }
            _ => {}
        }
    }

    let (sub_cost, _eff, _score, sub_bag, children, sub_leaves, sub_any, sub_inter) = best.unwrap();
    *bag = sub_bag;
    for (k, v) in sub_leaves {
        *missing_leaves.entry(k).or_insert(0) += v;
    }
    missing_any.extend(sub_any);
    intermediate_ids.extend(sub_inter);

    (
        sub_cost,
        CraftNode {
            item_id: item.id.clone(),
            zh,
            icon_id,
            cost: item.cost,
            owned: false,
            is_recipe_scroll: false,
            children,
        },
    )
}

/// Returns true if the player already holds at least one owned component (or the item itself) of `item_id`.
pub fn has_any_owned_component(db: &MidwayDb, item_id: &str, bag: &[String]) -> bool {
    if bag.is_empty() {
        return false;
    }
    if bag.iter().any(|b| b == item_id) {
        return true;
    }
    bag.iter().any(|b| db.is_component_of(b, item_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> MidwayDb {
        MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json should load")
    }

    #[test]
    fn empty_bag_unions_all_tied_variants_for_ermacor_vambrace_and_treads() {
        let db = db();

        // 1. 艾莫克之鞋 (recursive multi-variant: 动力鞋 + 臂甲)
        let ermacor = resolve_craft_tree(&db, "item_treads_of_ermacor", &[], None).unwrap();
        assert_eq!(ermacor.variant_index, 0);
        for id in [
            "item_power_treads",
            "item_dc_vambrace",
            "item_bracer",
            "item_null_talisman",
            "item_wraith_band",
        ] {
            assert!(
                ermacor.intermediate_ids.contains(id),
                "ermacor empty bag missing intermediate {id}"
            );
            assert!(
                ermacor.missing_any_ids.contains(id),
                "ermacor empty bag missing_any {id}"
            );
        }
        for leaf in [
            "item_belt_of_strength",
            "item_robe",
            "item_boots_of_elves",
            "item_circlet",
            "item_gauntlets",
            "item_mantle",
            "item_slippers",
        ] {
            assert!(
                ermacor.missing_any_ids.contains(leaf),
                "ermacor empty bag missing leaf {leaf}"
            );
        }

        // 2. 臂甲 (direct 3-variant multi-recipe)
        let vambrace = resolve_craft_tree(&db, "item_dc_vambrace", &[], None).unwrap();
        assert_eq!(vambrace.variant_index, 0);
        for id in ["item_bracer", "item_null_talisman", "item_wraith_band"] {
            assert!(vambrace.intermediate_ids.contains(id));
            assert!(vambrace.missing_any_ids.contains(id));
        }
        for leaf in ["item_circlet", "item_gauntlets", "item_mantle", "item_slippers"] {
            assert!(vambrace.missing_any_ids.contains(leaf));
        }

        // 3. 动力鞋 (direct 3-variant leaf multi-recipe)
        let treads = resolve_craft_tree(&db, "item_power_treads", &[], None).unwrap();
        assert_eq!(treads.variant_index, 0);
        for leaf in [
            "item_boots",
            "item_gloves",
            "item_belt_of_strength",
            "item_robe",
            "item_boots_of_elves",
        ] {
            assert!(treads.missing_any_ids.contains(leaf));
        }
    }

    #[test]
    fn owning_exclusive_variant_part_prunes_other_variants() {
        let db = db();

        // Owning 护腕 locks 臂甲 (both direct and nested under 艾莫克之鞋) to the Bracer variant
        let bag_bracer = vec!["item_bracer".to_string()];
        for target in ["item_dc_vambrace", "item_treads_of_ermacor"] {
            let tree = resolve_craft_tree(&db, target, &bag_bracer, None).unwrap();
            assert!(tree.intermediate_ids.contains("item_bracer"));
            assert!(tree.missing_any_ids.contains("item_bracer"));
            assert!(tree.missing_any_ids.contains("item_gauntlets"));
            assert!(!tree.intermediate_ids.contains("item_null_talisman"));
            assert!(!tree.intermediate_ids.contains("item_wraith_band"));
            assert!(!tree.missing_any_ids.contains("item_null_talisman"));
            assert!(!tree.missing_any_ids.contains("item_wraith_band"));
            assert!(!tree.missing_any_ids.contains("item_mantle"));
            assert!(!tree.missing_any_ids.contains("item_slippers"));
        }

        // Owning 怨灵系带 locks 臂甲 to the Wraith Band variant (and excludes Bracer / Null)
        let bag_wb = vec!["item_wraith_band".to_string()];
        let vambrace_wb = resolve_craft_tree(&db, "item_dc_vambrace", &bag_wb, None).unwrap();
        assert_eq!(vambrace_wb.variant_index, 2);
        assert!(vambrace_wb.intermediate_ids.contains("item_wraith_band"));
        assert!(vambrace_wb.missing_any_ids.contains("item_slippers"));
        assert!(!vambrace_wb.intermediate_ids.contains("item_bracer"));
        assert!(!vambrace_wb.intermediate_ids.contains("item_null_talisman"));
        assert!(!vambrace_wb.missing_any_ids.contains("item_gauntlets"));
        assert!(!vambrace_wb.missing_any_ids.contains("item_mantle"));

        let ermacor_wb = resolve_craft_tree(&db, "item_treads_of_ermacor", &bag_wb, None).unwrap();
        assert!(ermacor_wb.intermediate_ids.contains("item_wraith_band"));
        assert!(!ermacor_wb.intermediate_ids.contains("item_bracer"));
        assert!(!ermacor_wb.intermediate_ids.contains("item_null_talisman"));
        // Meanwhile 动力鞋 still has no exclusive part in bag, so its 3 attribute leaves remain tied
        assert!(ermacor_wb.missing_any_ids.contains("item_belt_of_strength"));
        assert!(ermacor_wb.missing_any_ids.contains("item_robe"));
        assert!(ermacor_wb.missing_any_ids.contains("item_boots_of_elves"));
    }

    #[test]
    fn owning_shared_component_circlet_keeps_all_three_variants_tied() {
        let db = db();
        let bag = vec!["item_circlet".to_string()];

        for target in ["item_dc_vambrace", "item_treads_of_ermacor"] {
            let tree = resolve_craft_tree(&db, target, &bag, None).unwrap();
            for id in ["item_bracer", "item_null_talisman", "item_wraith_band"] {
                assert!(
                    tree.intermediate_ids.contains(id),
                    "{target} with shared circlet should keep intermediate {id}"
                );
                assert!(
                    tree.missing_any_ids.contains(id),
                    "{target} with shared circlet should keep missing_any {id}"
                );
            }
            for leaf in ["item_gauntlets", "item_mantle", "item_slippers"] {
                assert!(
                    tree.missing_any_ids.contains(leaf),
                    "{target} with shared circlet should keep leaf {leaf}"
                );
            }
        }
    }

    #[test]
    fn v031_fix11_shop_aware_disambiguation_never_highlights_mutually_exclusive_branches() {
        let db = db();
        let mk_set = |ids: &[&str]| -> HashSet<String> {
            ids.iter().map(|s| (*s).to_string()).collect()
        };

        // 1. Empty bag + shop has BOTH Bracer & Wraith Band (or Gauntlets & Slippers) -> ONLY ONE branch!
        for target in ["item_dc_vambrace", "item_treads_of_ermacor"] {
            let shop_both = mk_set(&["item_bracer", "item_wraith_band"]);
            let t = resolve_craft_tree_for_shop(&db, target, &[], None, &shop_both).unwrap();
            let has_bracer = t.intermediate_ids.contains("item_bracer") || t.missing_any_ids.contains("item_bracer");
            let has_wb = t.intermediate_ids.contains("item_wraith_band") || t.missing_any_ids.contains("item_wraith_band");
            assert!(
                has_bracer ^ has_wb,
                "{target}: shop with both bracer & wraith_band MUST pick exactly one branch (bracer={has_bracer}, wb={has_wb})"
            );

            let shop_leaves = mk_set(&["item_gauntlets", "item_slippers"]);
            let t2 = resolve_craft_tree_for_shop(&db, target, &[], None, &shop_leaves).unwrap();
            let has_g = t2.missing_any_ids.contains("item_gauntlets");
            let has_s = t2.missing_any_ids.contains("item_slippers");
            assert!(
                has_g ^ has_s,
                "{target}: shop with both gauntlets & slippers MUST pick exactly one branch (g={has_g}, s={has_s})"
            );

            // 2. Empty bag + shop has ONLY Wraith Band -> selects Wraith Band!
            let shop_only_wb = mk_set(&["item_wraith_band"]);
            let t3 = resolve_craft_tree_for_shop(&db, target, &[], None, &shop_only_wb).unwrap();
            assert!(t3.intermediate_ids.contains("item_wraith_band"));
            assert!(!t3.intermediate_ids.contains("item_bracer"));
            assert!(!t3.intermediate_ids.contains("item_null_talisman"));

            // 3. Bag has 1x Circlet (shared) + shop has BOTH Bracer & Null Talisman -> ONLY ONE branch!
            let bag_circ = vec!["item_circlet".to_string()];
            let shop_bn = mk_set(&["item_bracer", "item_null_talisman"]);
            let t4 = resolve_craft_tree_for_shop(&db, target, &bag_circ, None, &shop_bn).unwrap();
            let b = t4.intermediate_ids.contains("item_bracer");
            let n = t4.intermediate_ids.contains("item_null_talisman");
            assert!(
                b ^ n,
                "{target} w/ circlet: shop with both bracer & null MUST pick exactly one branch (b={b}, n={n})"
            );

            // 4. Bag has 1x Gauntlets (exclusive) + shop has BOTH Bracer & Wraith Band -> ONLY Bracer!
            let bag_g = vec!["item_gauntlets".to_string()];
            let t5 = resolve_craft_tree_for_shop(&db, target, &bag_g, None, &shop_both).unwrap();
            assert!(t5.intermediate_ids.contains("item_bracer"));
            assert!(!t5.intermediate_ids.contains("item_wraith_band"));
            assert!(!t5.missing_any_ids.contains("item_wraith_band"));
        }

        // 5. Power Treads: shop has BOTH Belt of Strength & Robe of the Magi -> ONLY ONE!
        let shop_treads = mk_set(&["item_belt_of_strength", "item_robe"]);
        let pt = resolve_craft_tree_for_shop(&db, "item_power_treads", &[], None, &shop_treads).unwrap();
        assert!(
            pt.missing_any_ids.contains("item_belt_of_strength") ^ pt.missing_any_ids.contains("item_robe"),
            "Power Treads MUST NOT highlight both Belt and Robe simultaneously"
        );

        // 6. Apex: shop has BOTH Reaver & Mystic Staff -> ONLY ONE!
        let shop_apex = mk_set(&["item_reaver", "item_mystic_staff"]);
        let apex = resolve_craft_tree_for_shop(&db, "item_dc_apex", &[], None, &shop_apex).unwrap();
        assert!(
            apex.missing_any_ids.contains("item_reaver") ^ apex.missing_any_ids.contains("item_mystic_staff"),
            "Apex MUST NOT highlight both Reaver and Mystic Staff simultaneously"
        );

        // 7. Trident: bag has Kaya + shop has BOTH Kaya & Sange and Yasha & Kaya -> ONLY ONE!
        let bag_kaya = vec!["item_kaya".to_string()];
        let shop_trident = mk_set(&["item_kaya_and_sange", "item_yasha_and_kaya"]);
        let tri = resolve_craft_tree_for_shop(&db, "item_dc_trident", &bag_kaya, None, &shop_trident).unwrap();
        let ks = tri.intermediate_ids.contains("item_kaya_and_sange") || tri.missing_any_ids.contains("item_kaya_and_sange");
        let yk = tri.intermediate_ids.contains("item_yasha_and_kaya") || tri.missing_any_ids.contains("item_yasha_and_kaya");
        assert!(
            ks ^ yk,
            "Trident w/ Kaya in bag MUST NOT highlight both Kaya&Sange and Yasha&Kaya simultaneously (ks={ks}, yk={yk})"
        );
    }

    #[test]
    fn all_craft_nodes_and_all_affixes_have_valid_non_empty_icons() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        const ITEMS_BIN: &[u8] = include_bytes!("../../../assets/midway_items.bin");
        const AUG_BIN: &[u8] = include_bytes!("../../../assets/midway_aug_icons.bin");

        let db = MidwayDb::from_json(DATA_BYTES).expect("midway_data.json must parse");
        let item_atlas = crate::core::atlas::PortraitAtlas::parse(ITEMS_BIN)
            .expect("midway_items.bin must parse");
        let aug_atlas = crate::core::atlas::PortraitAtlas::parse(AUG_BIN)
            .expect("midway_aug_icons.bin must parse");

        fn check_node(
            node: &CraftNode,
            atlas: &crate::core::atlas::PortraitAtlas,
            recipe_scroll_count: &mut usize,
        ) {
            assert!(
                node.icon_id > 0,
                "craft node {} has icon_id == 0 (black box!)",
                node.item_id
            );
            let bytes = atlas.get(node.icon_id).unwrap_or_else(|| {
                panic!(
                    "craft node {} icon_id={} missing from midway_items.bin",
                    node.item_id, node.icon_id
                )
            });
            assert!(
                !bytes.is_empty(),
                "craft node {} icon_id={} decoded empty bytes",
                node.item_id,
                node.icon_id
            );
            if node.is_recipe_scroll {
                *recipe_scroll_count += 1;
                assert_eq!(
                    node.icon_id,
                    crate::core::midway::data::RECIPE_SCROLL_ICON_ID
                );
            }
            for ch in &node.children {
                check_node(ch, atlas, recipe_scroll_count);
            }
        }

        let mut recipe_scroll_count = 0usize;
        for it in &db.raw.items {
            if let Some(tree) = resolve_craft_tree(&db, &it.id, &[], None) {
                check_node(&tree.root, &item_atlas, &mut recipe_scroll_count);
            }
        }
        assert!(
            recipe_scroll_count >= 90,
            "expected >= 90 recipe scroll nodes with official ui.recipe icon, got {recipe_scroll_count}"
        );

        let mut missing_augs = Vec::new();
        for af in &db.raw.affixes {
            let icon_id = db
                .aug_icon_id(&af.id, &af.target)
                .or_else(|| db.aug_icon_id(&af.short, ""));
            match icon_id {
                Some(id) if id > 0 && aug_atlas.get(id).is_some_and(|b| !b.is_empty()) => {}
                _ => missing_augs.push(format!("{} ({})", af.id, af.pool)),
            }
        }
        assert!(
            missing_augs.is_empty(),
            "all {} affixes must resolve to non-empty icons in midway_aug_icons.bin, missing {}: {:?}",
            db.raw.affixes.len(),
            missing_augs.len(),
            &missing_augs[..missing_augs.len().min(10)]
        );
    }

    #[test]
    fn v074_fix1_archetype_affinity_blocks_offbuild_lto_hijack_and_preserves_owned_parts() {
        let db = db();
        let mk_set = |ids: &[&str]| -> HashSet<String> {
            ids.iter().map(|s| (*s).to_string()).collect()
        };
        let headshot = BranchPreference {
            hero_npc: "npc_dota_hero_sniper",
            arch_id: "sniper_sniper_headshot_damage",
        };
        let grenade = BranchPreference {
            hero_npc: "npc_dota_hero_sniper",
            arch_id: "sniper_sniper_concussive_grenade",
        };
        let r2_bag = vec!["item_boots".to_string(), "item_blight_stone".to_string()];

        // 1. Free-toggle neutrality (v0.7.7): `item_dc_vambrace` and `item_treads_of_ermacor`
        //    freely toggle STR/AGI/INT once crafted, so all 3 branches yield the exact same
        //    terminal item and break ties purely by owned parts + shop availability / cost!
        let shop_null = mk_set(&["item_null_talisman"]);
        for target in ["item_dc_vambrace", "item_treads_of_ermacor"] {
            let tree = resolve_craft_tree_for_shop_with_pref(
                &db, target, &r2_bag, None, &shop_null, headshot,
            )
            .unwrap();
            assert!(
                tree.intermediate_ids.contains("item_null_talisman"),
                "{target}: free-toggle Vambrace must break ties via shop availability (Null Talisman)"
            );
            assert!(
                !tree.intermediate_ids.contains("item_wraith_band")
                    && !tree.missing_any_ids.contains("item_wraith_band"),
                "{target}: free-toggle Vambrace must NOT stick to off-shelf Wraith Band"
            );
        }

        // 2. Sniper Headshot + LTO Wraith Band -> selects Wraith Band normally
        let shop_wb = mk_set(&["item_wraith_band"]);
        let tree_wb = resolve_craft_tree_for_shop_with_pref(
            &db,
            "item_treads_of_ermacor",
            &r2_bag,
            None,
            &shop_wb,
            headshot,
        )
        .unwrap();
        assert!(tree_wb.intermediate_ids.contains("item_wraith_band"));

        // 3. Sniper Concussive Grenade (wraith_band +12.0, null_talisman +12.0) + LTO Null Talisman -> picks Null!
        let tree_grenade = resolve_craft_tree_for_shop_with_pref(
            &db,
            "item_treads_of_ermacor",
            &r2_bag,
            None,
            &shop_null,
            grenade,
        )
        .unwrap();
        assert!(
            tree_grenade.intermediate_ids.contains("item_null_talisman"),
            "Sniper Concussive Grenade (+12.0 null_talisman) should select Null Talisman when on LTO"
        );

        // 4. Owning exclusive part (Null Talisman or Mantle) ALWAYS preserves owned branch (no waste)
        for owned_part in ["item_null_talisman", "item_mantle"] {
            let bag_owned = vec![owned_part.to_string()];
            let tree_owned = resolve_craft_tree_for_shop_with_pref(
                &db,
                "item_dc_vambrace",
                &bag_owned,
                None,
                &shop_wb,
                headshot,
            )
            .unwrap();
            assert!(
                tree_owned.intermediate_ids.contains("item_null_talisman"),
                "Owning {owned_part} must stay on Null Talisman branch instead of wasting it"
            );
        }

        // 5. Power Treads toggles STR/AGI/INT freely: zero fixed primary-attribute dead bias,
        //    so any hero breaks Power Treads branch ties purely by shop availability / cost!
        let shop_robe = mk_set(&["item_robe"]);
        let pt_sniper = resolve_craft_tree_for_shop_with_pref(
            &db,
            "item_power_treads",
            &r2_bag,
            None,
            &shop_robe,
            headshot,
        )
        .unwrap();
        assert!(
            pt_sniper.missing_any_ids.contains("item_robe"),
            "Power Treads must break ties via shop availability without fixed primary-attribute bias"
        );

        // Universal hero (Windrunner) is neutral (0 bonus) -> breaks tie via shop availability (Robe)
        let wr_pref = BranchPreference {
            hero_npc: "npc_dota_hero_windrunner",
            arch_id: "windrunner_phys_focusfire",
        };
        let pt_wr = resolve_craft_tree_for_shop_with_pref(
            &db,
            "item_power_treads",
            &r2_bag,
            None,
            &shop_robe,
            wr_pref,
        )
        .unwrap();
        assert!(
            pt_wr.missing_any_ids.contains("item_robe"),
            "Universal hero should break Power Treads tie via shop availability"
        );
    }

    #[test]
    fn v077_free_toggle_vambrace_and_apex_break_ties_by_bag_and_shop_not_attribute_affinity() {
        let db = db();
        let mk_set = |ids: &[&str]| -> HashSet<String> {
            ids.iter().map(|s| (*s).to_string()).collect()
        };
        let ursa_sg = BranchPreference {
            hero_npc: "npc_dota_hero_ursa",
            arch_id: "neutral:side_gunner",
        };
        // Ursa with Power Treads + Circlet in bag and Wraith Band on shop Column 0:
        // Vambrace (sub-tree of Treads of Ermacor) must pick Wraith Band rather than Bracer!
        let bag_ursa = vec![
            "item_power_treads".to_string(),
            "item_circlet".to_string(),
        ];
        let shop_wb = mk_set(&["item_wraith_band", "item_slippers"]);
        for target in ["item_dc_vambrace", "item_treads_of_ermacor"] {
            let tree = resolve_craft_tree_for_shop_with_pref(
                &db, target, &bag_ursa, None, &shop_wb, ursa_sg,
            )
            .unwrap();
            assert!(
                tree.intermediate_ids.contains("item_wraith_band"),
                "{target}: Ursa with Circlet + shop Wraith Band must select Wraith Band branch"
            );
            assert!(
                tree.missing_any_ids.contains("item_slippers"),
                "{target}: missing parts must include Slippers of Agility"
            );
        }

        // Apex also freely toggles STR/AGI/INT: on any hero, shop Mystic Staff breaks ties!
        let shop_staff = mk_set(&["item_mystic_staff"]);
        let apex = resolve_craft_tree_for_shop_with_pref(
            &db,
            "item_dc_apex",
            &[],
            None,
            &shop_staff,
            ursa_sg,
        )
        .unwrap();
        assert!(
            apex.missing_any_ids.contains("item_mystic_staff"),
            "Apex must break branch ties via shop Mystic Staff without attribute-affinity bias"
        );
    }
}
