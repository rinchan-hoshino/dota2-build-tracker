use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const RPG_CATALOG_SCHEMA_VERSION: u32 = 2;

/// Approved difficulty-5 survival / sustain item pool for `BuildSlotRole::Survival` (Spec §3.2).
pub const SURVIVAL_ITEM_POOL: &[&str] = &[
    "item_satanic",
    "item_black_king_bar",
    "item_hurricane_pike",
    "item_shivas_guard",
    "item_heart",
    "item_skadi",
    "item_bloodstone",
    "item_crimson_guard",
    "item_pipe",
    "item_assault",
    "item_aeon_disk",
    "item_wind_waker",
];

/// Deterministic 6-slot build roles for full 6-item management (Spec §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BuildSlotRole {
    Boot,
    Tempo,
    Core1,
    Core2,
    Antique,
    Survival,
}

impl BuildSlotRole {
    pub const ALL: [BuildSlotRole; 6] = [
        BuildSlotRole::Boot,
        BuildSlotRole::Tempo,
        BuildSlotRole::Core1,
        BuildSlotRole::Core2,
        BuildSlotRole::Antique,
        BuildSlotRole::Survival,
    ];

    pub fn zh_label(self) -> &'static str {
        match self {
            BuildSlotRole::Boot => "鞋类",
            BuildSlotRole::Tempo => "过渡",
            BuildSlotRole::Core1 => "核 1",
            BuildSlotRole::Core2 => "核 2",
            BuildSlotRole::Antique => "古董",
            BuildSlotRole::Survival => "保命",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSlotSpec {
    pub role: BuildSlotRole,
    #[serde(default)]
    pub early_item: Option<String>,
    pub final_item: String,
    pub buy_priority: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumablePriority {
    pub item_id: String,
    pub min_round: u8,
    pub deal_priority: u8,
    pub short_reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ArchetypeProfile {
    #[default]
    RangedPhysical,
    MeleePhysical,
    SpellBurst,
    FrontlineTank,
    AuraSupport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpgCatalog {
    pub schema_version: u32,
    pub game_patch: String,
    pub updated_at: String,
    pub attribution: String,
    pub reroll_base_cost: u32,
    pub heroes: Vec<RpgHeroEntry>,
    pub items: Vec<RpgItemDef>,
    pub souvenirs: Vec<SouvenirDef>,
    pub affixes: Vec<AffixDef>,
    pub archetypes: Vec<ArchetypePlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpgHeroEntry {
    pub hero_id: u16,
    pub npc_name: String,
    pub zh_name: String,
    pub default_unlocked: bool,
    pub d5_winrate: f32,
    pub d5_games: u32,
    pub aura_tags: Vec<String>,
    /// [前排抗伤, 清兵爆发, 单体输出, 控场保人]
    pub role_dims: [f32; 4],
    pub short_reason: String,
    pub archetype_ids: Vec<String>,
    /// v2: Official ability icon IDs [Q, W, E, R] in `assets/rpg_icons.bin`.
    #[serde(default)]
    pub ability_icon_ids: [u16; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpgItemDef {
    pub item_id: String,
    pub icon_id: u16,
    pub zh_name: String,
    pub cost: u32,
    pub is_antique: bool,
    pub components: Vec<String>,
    pub short_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SouvenirDef {
    pub souvenir_id: String,
    pub icon_id: u16,
    pub zh_name: String,
    pub hero_id: Option<u16>,
    pub is_route_anchor: bool,
    pub d5_winrate: f32,
    pub archetype_weights: Vec<(String, f32)>,
    pub short_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AffixDef {
    pub affix_id: String,
    pub icon_id: u16,
    pub zh_name: String,
    pub tier: u8,
    pub archetype_weights: Vec<(String, f32)>,
    pub short_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchetypePlan {
    pub id: String,
    pub hero_id: u16,
    pub zh_name: String,
    pub short_desc: String,
    pub d5_winrate: f32,
    pub core_souvenirs: Vec<String>,
    pub key_items: Vec<String>,
    /// v2: Full 6-slot build plan covering Boot/Tempo/Core1/Core2/Antique/Survival.
    #[serde(default)]
    pub build_slots: Vec<BuildSlotSpec>,
    /// v2: Non-slot consumables (Aghanim's Shard / Moon Shard).
    #[serde(default)]
    pub consumables: Vec<ConsumablePriority>,
    /// Ordered target item IDs mirrored from `build_slots` by `buy_priority` (length == 6 in v2).
    pub target_items: Vec<String>,
    pub skill_order: Vec<u8>,
    pub skill_summary: String,
    /// v2: Official Simplified Chinese ability names [Q, W, E, R] for affix & augment scoring.
    #[serde(default)]
    pub ability_zh_names: [String; 4],
    /// v2: Official ability icon IDs [Q, W, E, R] in `assets/rpg_icons.bin`.
    #[serde(default)]
    pub ability_icon_ids: [u16; 4],
    /// v2: Damage/defense profile used to evaluate curse severity.
    #[serde(default)]
    pub profile: ArchetypeProfile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotBuildStage {
    FinalOwned,
    EarlyReady,
    BuildingEarly,
    BuildingFinal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSlotProgress {
    pub role: BuildSlotRole,
    pub buy_priority: u8,
    pub early_item: Option<String>,
    pub final_item: String,
    pub active_target_item_id: String,
    pub stage: SlotBuildStage,
    pub recipe: RecipeProgress,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeProgress {
    pub target_item_id: String,
    pub owned_target: bool,
    pub owned_components: Vec<String>,
    pub missing_components: Vec<String>,
    pub total_cost: u32,
    pub remaining_gold: u32,
}

/// Fast indexed lookup wrapper around `RpgCatalog`.
#[derive(Debug, Clone)]
pub struct RpgCatalogDb {
    pub catalog: RpgCatalog,
    pub hero_by_id: HashMap<u16, usize>,
    pub hero_by_npc: HashMap<String, u16>,
    pub item_by_id: HashMap<String, usize>,
    pub souvenir_by_id: HashMap<String, usize>,
    pub affix_by_id: HashMap<String, usize>,
    pub archetype_by_id: HashMap<String, usize>,
}

impl RpgCatalogDb {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let catalog: RpgCatalog = serde_json::from_slice(bytes)
            .map_err(|e| format!("Invalid rpg_catalog.json: {e}"))?;
        if catalog.schema_version != RPG_CATALOG_SCHEMA_VERSION {
            return Err(format!(
                "Unsupported rpg_catalog schema_version: {} (expected {})",
                catalog.schema_version, RPG_CATALOG_SCHEMA_VERSION
            ));
        }
        Ok(Self::from_catalog(catalog))
    }

    pub fn from_catalog(catalog: RpgCatalog) -> Self {
        let mut hero_by_id = HashMap::with_capacity(catalog.heroes.len());
        let mut hero_by_npc = HashMap::with_capacity(catalog.heroes.len());
        for (i, h) in catalog.heroes.iter().enumerate() {
            hero_by_id.insert(h.hero_id, i);
            hero_by_npc.insert(h.npc_name.to_ascii_lowercase(), h.hero_id);
        }

        let mut item_by_id = HashMap::with_capacity(catalog.items.len());
        for (i, it) in catalog.items.iter().enumerate() {
            item_by_id.insert(it.item_id.clone(), i);
        }

        let mut souvenir_by_id = HashMap::with_capacity(catalog.souvenirs.len());
        for (i, s) in catalog.souvenirs.iter().enumerate() {
            souvenir_by_id.insert(s.souvenir_id.clone(), i);
        }

        let mut affix_by_id = HashMap::with_capacity(catalog.affixes.len());
        for (i, a) in catalog.affixes.iter().enumerate() {
            affix_by_id.insert(a.affix_id.clone(), i);
        }

        let mut archetype_by_id = HashMap::with_capacity(catalog.archetypes.len());
        for (i, arch) in catalog.archetypes.iter().enumerate() {
            archetype_by_id.insert(arch.id.clone(), i);
        }

        Self {
            catalog,
            hero_by_id,
            hero_by_npc,
            item_by_id,
            souvenir_by_id,
            affix_by_id,
            archetype_by_id,
        }
    }

    pub fn hero(&self, hero_id: u16) -> Option<&RpgHeroEntry> {
        self.hero_by_id
            .get(&hero_id)
            .and_then(|&i| self.catalog.heroes.get(i))
    }

    pub fn hero_id_by_npc(&self, npc: &str) -> Option<u16> {
        let lower = npc.trim().to_ascii_lowercase();
        if let Some(&id) = self.hero_by_npc.get(&lower) {
            return Some(id);
        }
        let prefixed = format!("npc_dota_hero_{lower}");
        self.hero_by_npc.get(&prefixed).copied()
    }

    pub fn item(&self, item_id: &str) -> Option<&RpgItemDef> {
        self.item_by_id
            .get(item_id)
            .and_then(|&i| self.catalog.items.get(i))
    }

    pub fn souvenir(&self, souvenir_id: &str) -> Option<&SouvenirDef> {
        self.souvenir_by_id
            .get(souvenir_id)
            .and_then(|&i| self.catalog.souvenirs.get(i))
    }

    pub fn affix(&self, affix_id: &str) -> Option<&AffixDef> {
        self.affix_by_id
            .get(affix_id)
            .and_then(|&i| self.catalog.affixes.get(i))
    }

    pub fn archetype(&self, archetype_id: &str) -> Option<&ArchetypePlan> {
        self.archetype_by_id
            .get(archetype_id)
            .and_then(|&i| self.catalog.archetypes.get(i))
    }

    pub fn archetypes_for_hero(&self, hero_id: u16) -> Vec<&ArchetypePlan> {
        if let Some(h) = self.hero(hero_id) {
            let mut out: Vec<&ArchetypePlan> = h
                .archetype_ids
                .iter()
                .filter_map(|id| self.archetype(id))
                .collect();
            if !out.is_empty() {
                return out;
            }
            out.extend(self.catalog.archetypes.iter().filter(|a| a.hero_id == hero_id));
            out
        } else {
            self.catalog
                .archetypes
                .iter()
                .filter(|a| a.hero_id == hero_id)
                .collect()
        }
    }

    /// Recursively expand an item into its base leaf components (cycle-safe).
    pub fn expand_leaf_components(&self, item_id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut visiting = HashSet::new();
        self.expand_recursive(item_id, &mut visiting, &mut out);
        out
    }

    fn expand_recursive(
        &self,
        item_id: &str,
        visiting: &mut HashSet<String>,
        out: &mut Vec<String>,
    ) {
        let Some(def) = self.item(item_id) else {
            out.push(item_id.to_string());
            return;
        };
        if def.components.is_empty() || !visiting.insert(item_id.to_string()) {
            out.push(item_id.to_string());
            return;
        }
        for comp in &def.components {
            self.expand_recursive(comp, visiting, out);
        }
        visiting.remove(item_id);
    }

    /// Compute exact missing components and remaining gold for `target_item_id`,
    /// mutating `available_owned` by consuming matched items so multiple targets don't double-count.
    pub fn compute_recipe_progress(
        &self,
        target_item_id: &str,
        available_owned: &mut HashMap<String, u8>,
    ) -> RecipeProgress {
        let total_cost = self.item(target_item_id).map(|i| i.cost).unwrap_or(0);
        if consume_one(available_owned, target_item_id) {
            return RecipeProgress {
                target_item_id: target_item_id.to_string(),
                owned_target: true,
                owned_components: vec![target_item_id.to_string()],
                missing_components: Vec::new(),
                total_cost,
                remaining_gold: 0,
            };
        }

        let mut owned_components = Vec::new();
        let mut missing_components = Vec::new();
        let mut visiting = HashSet::new();
        let remaining_gold = self.match_recipe_node(
            target_item_id,
            available_owned,
            &mut visiting,
            &mut owned_components,
            &mut missing_components,
        );

        RecipeProgress {
            target_item_id: target_item_id.to_string(),
            owned_target: false,
            owned_components,
            missing_components,
            total_cost,
            remaining_gold,
        }
    }

    /// Recursively match owned components and compute exact remaining gold,
    /// explicitly accounting for each composite node's recipe scroll fee
    /// (`def.cost.saturating_sub(sum(direct_components.cost))`).
    fn match_recipe_node(
        &self,
        item_id: &str,
        owned: &mut HashMap<String, u8>,
        visiting: &mut HashSet<String>,
        owned_out: &mut Vec<String>,
        missing_out: &mut Vec<String>,
    ) -> u32 {
        let Some(def) = self.item(item_id) else {
            missing_out.push(item_id.to_string());
            return 0;
        };
        if def.components.is_empty() || !visiting.insert(item_id.to_string()) {
            missing_out.push(item_id.to_string());
            return def.cost;
        }

        let direct_comp_sum: u32 = def
            .components
            .iter()
            .map(|c| self.item(c).map(|i| i.cost).unwrap_or(0))
            .sum();
        let recipe_fee = def.cost.saturating_sub(direct_comp_sum);
        let mut remaining = recipe_fee;

        for comp in &def.components {
            if consume_one(owned, comp) {
                owned_out.push(comp.clone());
            } else if self
                .item(comp)
                .map(|c| !c.components.is_empty())
                .unwrap_or(false)
            {
                remaining = remaining.saturating_add(self.match_recipe_node(
                    comp,
                    owned,
                    visiting,
                    owned_out,
                    missing_out,
                ));
            } else {
                missing_out.push(comp.clone());
                remaining = remaining.saturating_add(self.item(comp).map(|i| i.cost).unwrap_or(0));
            }
        }
        visiting.remove(item_id);
        remaining
    }

    /// Total core target gold for an archetype (used as denominator for sunk-cost ratio).
    pub fn archetype_core_gold(&self, archetype_id: &str) -> u32 {
        let Some(arch) = self.archetype(archetype_id) else {
            return 1;
        };
        let sum: u32 = arch
            .target_items
            .iter()
            .map(|tid| self.item(tid).map(|i| i.cost).unwrap_or(0))
            .sum();
        sum.max(1)
    }

    /// Build a multiset of owned item IDs from a slice.
    pub fn owned_multiset(owned_items: &[String]) -> HashMap<String, u8> {
        let mut m = HashMap::with_capacity(owned_items.len());
        for it in owned_items {
            if !it.is_empty() && it != "empty" {
                let c = m.entry(it.clone()).or_insert(0u8);
                *c = c.saturating_add(1);
            }
        }
        m
    }

    /// Compute staged 6-slot build progress for `arch` at `round` with `owned_items` (Spec §3.2.7).
    /// Non-double-counting: consumes completed `final_item`s first, then completed `early_item`s,
    /// then matches remaining components in `buy_priority` order.
    pub fn compute_build_slots_progress(
        &self,
        arch: &ArchetypePlan,
        round: u8,
        owned_items: &[String],
    ) -> Vec<BuildSlotProgress> {
        let slots = &arch.build_slots;
        if slots.is_empty() {
            let mut owned = Self::owned_multiset(owned_items);
            return arch
                .target_items
                .iter()
                .enumerate()
                .map(|(i, tid)| {
                    let recipe = self.compute_recipe_progress(tid, &mut owned);
                    let stage = if recipe.owned_target {
                        SlotBuildStage::FinalOwned
                    } else {
                        SlotBuildStage::BuildingFinal
                    };
                    let role = BuildSlotRole::ALL
                        .get(i)
                        .copied()
                        .unwrap_or(BuildSlotRole::Core1);
                    BuildSlotProgress {
                        role,
                        buy_priority: (i + 1) as u8,
                        early_item: None,
                        final_item: tid.clone(),
                        active_target_item_id: tid.clone(),
                        stage,
                        recipe,
                    }
                })
                .collect();
        }

        let mut owned = Self::owned_multiset(owned_items);
        let n = slots.len();
        let mut final_owned = vec![false; n];
        let mut early_owned = vec![false; n];

        // Pass 1: match completed final items
        for (i, slot) in slots.iter().enumerate() {
            if consume_one(&mut owned, &slot.final_item) {
                final_owned[i] = true;
            }
        }

        // Pass 2: match completed early transition items for slots not yet finalized
        for (i, slot) in slots.iter().enumerate() {
            if !final_owned[i] {
                if let Some(ref early) = slot.early_item {
                    if consume_one(&mut owned, early) {
                        early_owned[i] = true;
                    }
                }
            }
        }

        // Count how many non-Boot slots are already finalized (determines when Boot upgrades)
        let non_boot_final_count = slots
            .iter()
            .enumerate()
            .filter(|(i, s)| s.role != BuildSlotRole::Boot && final_owned[*i])
            .count();
        let core_ready_count = slots
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                matches!(
                    s.role,
                    BuildSlotRole::Tempo | BuildSlotRole::Core1 | BuildSlotRole::Core2 | BuildSlotRole::Antique
                ) && (final_owned[*i] || early_owned[*i])
            })
            .count();

        // Pass 3: compute recipe progress in `buy_priority` order
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&i| (slots[i].buy_priority, i));

        let mut results: Vec<Option<BuildSlotProgress>> = vec![None; n];
        for i in order {
            let slot = &slots[i];
            if final_owned[i] {
                let total_cost = self.item(&slot.final_item).map(|d| d.cost).unwrap_or(0);
                results[i] = Some(BuildSlotProgress {
                    role: slot.role,
                    buy_priority: slot.buy_priority,
                    early_item: slot.early_item.clone(),
                    final_item: slot.final_item.clone(),
                    active_target_item_id: slot.final_item.clone(),
                    stage: SlotBuildStage::FinalOwned,
                    recipe: RecipeProgress {
                        target_item_id: slot.final_item.clone(),
                        owned_target: true,
                        owned_components: vec![slot.final_item.clone()],
                        missing_components: Vec::new(),
                        total_cost,
                        remaining_gold: 0,
                    },
                });
                continue;
            }

            if early_owned[i] {
                let early_id = slot.early_item.as_ref().unwrap();
                let should_upgrade_now = match slot.role {
                    BuildSlotRole::Boot => non_boot_final_count >= 4,
                    _ => round >= 7 || core_ready_count >= 4,
                };
                if should_upgrade_now && early_id != &slot.final_item {
                    // Return the owned early_item into the pool so `final_item` recipe deducts it cleanly
                    *owned.entry(early_id.clone()).or_insert(0) += 1;
                    let recipe = self.compute_recipe_progress(&slot.final_item, &mut owned);
                    results[i] = Some(BuildSlotProgress {
                        role: slot.role,
                        buy_priority: slot.buy_priority,
                        early_item: slot.early_item.clone(),
                        final_item: slot.final_item.clone(),
                        active_target_item_id: slot.final_item.clone(),
                        stage: SlotBuildStage::BuildingFinal,
                        recipe,
                    });
                } else {
                    let early_cost = self.item(early_id).map(|d| d.cost).unwrap_or(0);
                    results[i] = Some(BuildSlotProgress {
                        role: slot.role,
                        buy_priority: slot.buy_priority,
                        early_item: slot.early_item.clone(),
                        final_item: slot.final_item.clone(),
                        active_target_item_id: early_id.clone(),
                        stage: SlotBuildStage::EarlyReady,
                        recipe: RecipeProgress {
                            target_item_id: early_id.clone(),
                            owned_target: true,
                            owned_components: vec![early_id.clone()],
                            missing_components: Vec::new(),
                            total_cost: early_cost,
                            remaining_gold: 0,
                        },
                    });
                }
                continue;
            }

            // Neither final nor early is owned yet
            let use_early = round <= 6
                && slot
                    .early_item
                    .as_deref()
                    .is_some_and(|e| !e.is_empty() && e != slot.final_item);
            let (stage, active_target) = if use_early {
                (
                    SlotBuildStage::BuildingEarly,
                    slot.early_item.clone().unwrap(),
                )
            } else {
                (SlotBuildStage::BuildingFinal, slot.final_item.clone())
            };
            let recipe = self.compute_recipe_progress(&active_target, &mut owned);
            results[i] = Some(BuildSlotProgress {
                role: slot.role,
                buy_priority: slot.buy_priority,
                early_item: slot.early_item.clone(),
                final_item: slot.final_item.clone(),
                active_target_item_id: active_target,
                stage,
                recipe,
            });
        }

        results.into_iter().flatten().collect()
    }

    /// Gold value of owned items that directly contribute to `archetype_id`'s target items.
    pub fn owned_route_gold(&self, archetype_id: &str, owned_items: &[String]) -> u32 {
        let Some(arch) = self.archetype(archetype_id) else {
            return 0;
        };
        let mut owned = Self::owned_multiset(owned_items);
        let mut sunk = 0u32;
        for tid in &arch.target_items {
            let prog = self.compute_recipe_progress(tid, &mut owned);
            if prog.owned_target {
                sunk = sunk.saturating_add(prog.total_cost);
            } else {
                for oc in &prog.owned_components {
                    sunk = sunk.saturating_add(self.item(oc).map(|i| i.cost).unwrap_or(0));
                }
            }
        }
        sunk
    }
}

fn consume_one(counts: &mut HashMap<String, u8>, key: &str) -> bool {
    if let Some(c) = counts.get_mut(key) {
        if *c > 0 {
            *c -= 1;
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_db() -> RpgCatalogDb {
        RpgCatalogDb::from_catalog(RpgCatalog {
            schema_version: RPG_CATALOG_SCHEMA_VERSION,
            game_patch: "7.42a".into(),
            updated_at: "2026-12-25".into(),
            attribution: "MIT".into(),
            reroll_base_cost: 150,
            heroes: vec![],
            items: vec![
                RpgItemDef {
                    item_id: "item_energy_booster".into(),
                    icon_id: 1,
                    zh_name: "能量之球".into(),
                    cost: 800,
                    is_antique: false,
                    components: vec![],
                    short_tag: "回蓝续航".into(),
                },
                RpgItemDef {
                    item_id: "item_staff_of_wizardry".into(),
                    icon_id: 2,
                    zh_name: "魔力法杖".into(),
                    cost: 1000,
                    is_antique: false,
                    components: vec![],
                    short_tag: "核心增伤".into(),
                },
                RpgItemDef {
                    item_id: "item_star_scroll".into(),
                    icon_id: 3,
                    zh_name: "星穹卷轴".into(),
                    cost: 420,
                    is_antique: false,
                    components: vec![],
                    short_tag: "合古董".into(),
                },
                RpgItemDef {
                    item_id: "item_antique_star".into(),
                    icon_id: 4,
                    zh_name: "星穹权杖".into(),
                    cost: 2220,
                    is_antique: true,
                    components: vec![
                        "item_energy_booster".into(),
                        "item_staff_of_wizardry".into(),
                        "item_star_scroll".into(),
                    ],
                    short_tag: "核心爆发".into(),
                },
            ],
            souvenirs: vec![],
            affixes: vec![],
            archetypes: vec![],
        })
    }

    #[test]
    fn recipe_progress_deducts_owned_components_accurately() {
        let db = sample_db();
        let mut owned = RpgCatalogDb::owned_multiset(&[
            "item_energy_booster".into(),
            "item_staff_of_wizardry".into(),
        ]);
        let prog = db.compute_recipe_progress("item_antique_star", &mut owned);
        assert!(!prog.owned_target);
        assert_eq!(prog.owned_components.len(), 2);
        assert_eq!(prog.missing_components, vec!["item_star_scroll".to_string()]);
        assert_eq!(prog.remaining_gold, 420);
    }

    #[test]
    fn recipe_progress_includes_scroll_recipe_fee_without_underestimation() {
        let db = RpgCatalogDb::from_catalog(RpgCatalog {
            schema_version: RPG_CATALOG_SCHEMA_VERSION,
            game_patch: "7.42a".into(),
            updated_at: "2026-12-25".into(),
            attribution: "MIT".into(),
            reroll_base_cost: 150,
            heroes: vec![],
            items: vec![
                RpgItemDef {
                    item_id: "item_broadsword".into(),
                    icon_id: 1,
                    zh_name: "阔剑".into(),
                    cost: 1000,
                    is_antique: false,
                    components: vec![],
                    short_tag: "攻击散件".into(),
                },
                RpgItemDef {
                    item_id: "item_chainmail".into(),
                    icon_id: 2,
                    zh_name: "锁子甲".into(),
                    cost: 550,
                    is_antique: false,
                    components: vec![],
                    short_tag: "护甲散件".into(),
                },
                RpgItemDef {
                    item_id: "item_blade_mail".into(),
                    icon_id: 3,
                    zh_name: "刃甲".into(),
                    cost: 2100, // 1000 + 550 + 550 recipe scroll fee
                    is_antique: false,
                    components: vec!["item_broadsword".into(), "item_chainmail".into()],
                    short_tag: "反伤抗打".into(),
                },
            ],
            souvenirs: vec![],
            affixes: vec![],
            archetypes: vec![],
        });

        // Owning nothing => full 2100 gold
        let mut owned_none = HashMap::new();
        let p0 = db.compute_recipe_progress("item_blade_mail", &mut owned_none);
        assert_eq!(p0.remaining_gold, 2100);

        // Owning broadsword (1000) => chainmail (550) + recipe fee (550) = 1100
        let mut owned_one = RpgCatalogDb::owned_multiset(&["item_broadsword".into()]);
        let p1 = db.compute_recipe_progress("item_blade_mail", &mut owned_one);
        assert_eq!(p1.remaining_gold, 1100);

        // Owning both components => recipe scroll fee (550) still accurately accounted for
        let mut owned_both =
            RpgCatalogDb::owned_multiset(&["item_broadsword".into(), "item_chainmail".into()]);
        let p2 = db.compute_recipe_progress("item_blade_mail", &mut owned_both);
        assert_eq!(p2.remaining_gold, 550);
    }
}
