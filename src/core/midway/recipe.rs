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

/// Compute remaining gold & missing leaf components for `item_id` using a mutable bag snapshot.
/// For multi-recipe items, selects the variant with the lowest remaining gold cost unless `forced_variant` is provided.
pub fn resolve_craft_tree(
    db: &MidwayDb,
    item_id: &str,
    bag: &[String],
    forced_variant: Option<usize>,
) -> Option<CraftTree> {
    let it = db.item(item_id)?;
    let variant_count = it.recipes.len().max(1);

    // Already completed in bag?
    if bag.iter().any(|b| b == item_id) {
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

    let mut best: Option<(
        i32,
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
            let (c, node) = build_node(
                db,
                part_id,
                &mut bag_rem,
                &mut missing_leaves,
                &mut missing_any,
                &mut inter_ids,
            );
            rem_cost += c;
            children.push(node);
        }

        if it.recipe_cost > 0 {
            children.push(CraftNode {
                item_id: format!("recipe:{}", it.id),
                zh: "合成卷轴".to_string(),
                icon_id: 0,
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

        match &mut best {
            None => {
                best = Some((rem_cost, v_idx, root, missing_leaves, missing_any, inter_ids));
            }
            Some(b) if rem_cost < b.0 => {
                *b = (rem_cost, v_idx, root, missing_leaves, missing_any, inter_ids);
            }
            Some(b) if rem_cost == b.0 => {
                b.4.extend(missing_any);
                b.5.extend(inter_ids);
            }
            _ => {}
        }
    }

    let (rem_cost, v_idx, root, missing_parts, missing_any_ids, intermediate_ids) = best?;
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

fn build_node(
    db: &MidwayDb,
    item_id: &str,
    bag: &mut Vec<String>,
    missing_leaves: &mut BTreeMap<String, usize>,
    missing_any: &mut HashSet<String>,
    intermediate_ids: &mut HashSet<String>,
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

    // Choose cheapest sub-variant against current bag; union `missing_any` & `intermediate_ids`
    // across all tied-minimum-cost variants while keeping the primary variant's craft tree.
    let mut best: Option<(
        i32,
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
            let (c, node) = build_node(
                db,
                p,
                &mut sub_bag,
                &mut sub_leaves,
                &mut sub_any,
                &mut sub_inter,
            );
            sub_cost += c;
            children.push(node);
        }

        if item.recipe_cost > 0 {
            children.push(CraftNode {
                item_id: format!("recipe:{}", item.id),
                zh: "合成卷轴".to_string(),
                icon_id: 0,
                cost: item.recipe_cost,
                owned: false,
                is_recipe_scroll: true,
                children: Vec::new(),
            });
        }

        match &mut best {
            None => {
                best = Some((sub_cost, sub_bag, children, sub_leaves, sub_any, sub_inter));
            }
            Some(b) if sub_cost < b.0 => {
                *b = (sub_cost, sub_bag, children, sub_leaves, sub_any, sub_inter);
            }
            Some(b) if sub_cost == b.0 => {
                b.4.extend(sub_any);
                b.5.extend(sub_inter);
            }
            _ => {}
        }
    }

    let (sub_cost, sub_bag, children, sub_leaves, sub_any, sub_inter) = best.unwrap();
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
}
