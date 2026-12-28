use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Four player-facing build archetypes in Midway of Madness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Archetype {
    Physical,
    Magic,
    Frontline,
    Support,
}

impl Archetype {
    pub const ALL: [Archetype; 4] = [
        Archetype::Physical,
        Archetype::Magic,
        Archetype::Frontline,
        Archetype::Support,
    ];

    pub fn zh(self) -> &'static str {
        match self {
            Archetype::Physical => "物理",
            Archetype::Magic => "法系",
            Archetype::Frontline => "前排",
            Archetype::Support => "辅助",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Archetype::Physical => "physical",
            Archetype::Magic => "magic",
            Archetype::Frontline => "frontline",
            Archetype::Support => "support",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "physical" => Some(Archetype::Physical),
            "magic" => Some(Archetype::Magic),
            "frontline" => Some(Archetype::Frontline),
            "support" => Some(Archetype::Support),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemCategory {
    Normal,
    Antique,
    Special,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchItemStat {
    /// Natural single-list score: `EB_eq_delta(kappa=80) * min(pick_rate / 0.15, 1.0)`.
    pub score: f32,
    /// Equal-wealth controlled win-rate delta (percentage points, e.g. `+8.7`).
    pub eq_delta: f32,
    /// Pick rate inside this archetype (0.0..=1.0).
    pub pick_rate: f32,
    pub sample_n: u32,
}

/// Complete 6-slot Diff-5 build kit family (4/6 overlap clustered, trap-filtered).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchKit {
    /// Official 6-slot representative build (boots -> antiques -> core by cost desc).
    pub items: [String; 6],
    /// Diff-5 6-slot family clear win rate (%).
    pub win_rate: f32,
    /// `win_rate - arch.full6_mean_wr` (percentage points).
    pub wr_delta: f32,
    /// Share of full-6 runs in this archetype (`0.0..=100.0`).
    pub pick_pct: f32,
    pub sample_n: u32,
    /// Up to 3 most common swap items within this family (valid shop items in `items` table).
    #[serde(default)]
    pub flex_items: Vec<String>,
}

/// Per-archetype early/mid transition item (valid shop equipment, empirically positive).
/// Round fields stay strictly silent in backend data (never rendered as round text in UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchTransitionItem {
    pub item_id: String,
    pub delta_pct: f32,
    pub replace_rate: f32,
    pub buy_p50_round: u8,
    pub sell_p50_round: u8,
    pub sample_n: u32,
}

/// Silent per-archetype item completion timing (backend tie-breaking only, never shown in UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchItemTiming {
    pub p25_round: u8,
    pub p50_round: u8,
    pub p75_round: u8,
    pub early_wr: f32,
    pub mid_wr: f32,
    pub late_wr: f32,
}

/// Empirical `(augment x item)` socket synergy baked from weighted Diff 5..=8 regular runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AugmentItemSynergy {
    pub item_id: String,
    /// Weighted clear win rate (%) when this augment is socketed on `item_id`.
    pub win_rate: f32,
    /// Win-rate delta vs this augment's overall average win rate (percentage points).
    pub wr_delta: f32,
    /// Share of all sockets of this augment placed on `item_id` (`0.0..=100.0`).
    pub pick_pct: f32,
    /// Raw unweighted socket sample count.
    pub sample_n: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeroBuildArchetype {
    /// Stable slug ID (e.g. `"kunkka_magic_ship"`, `"hoodwink_phys_acorn"`).
    pub id: String,
    /// Concise Chinese short name (`3..=4` chars, e.g. `"法系鬼船"`, `"物理水刀"`).
    pub name_zh: String,
    /// Broad role category (`Physical | Magic | Frontline | Support`).
    pub role_archetype: Archetype,
    /// Unbiased Diff-5 clear win rate in percent (e.g. `58.3`).
    pub win_rate: f32,
    pub sample_n: u32,
    /// Mean Diff-5 clear win rate (%) across all full-6-slot runs in this archetype.
    #[serde(default)]
    pub full6_mean_wr: f32,
    /// Total full-6-slot Diff-5 runs in this archetype.
    #[serde(default)]
    pub full6_n: u32,
    /// Adaptive trap-filtered complete 6-slot kits (`1..=8`, sorted by `win_rate` desc).
    #[serde(default)]
    pub kits: Vec<ArchKit>,
    /// Positive-delta shop-buyable transition items (max 6, default unstarred).
    #[serde(default)]
    pub transitions: Vec<ArchTransitionItem>,
    /// Silent per-item timing distribution (`item_id -> ArchItemTiming`).
    #[serde(default)]
    pub item_timings: BTreeMap<String, ArchItemTiming>,
    /// Core opening DoorPrize souvenirs (short IDs) that trigger a ONE-TIME auto-switch.
    #[serde(default)]
    pub opening_souvenirs: Vec<String>,
    /// Conditional R0 win rate (%) for each souvenir in `opening_souvenirs`.
    #[serde(default)]
    pub opening_souvenir_wr: BTreeMap<String, f32>,
    /// Archetype-conditioned natural single-list item stats (`item_id -> ArchItemStat`).
    #[serde(default)]
    pub item_stats: BTreeMap<String, ArchItemStat>,
    /// Archetype-conditioned augment win deltas (`aug_short -> delta_pct`).
    #[serde(default)]
    pub aug_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned souvenir win deltas (`souv_short -> delta_pct`).
    #[serde(default)]
    pub souv_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned visitor option win deltas (`"Npc:option" -> delta_pct`).
    #[serde(default)]
    pub visitor_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned LTO item/relic win deltas (`item_id -> delta_pct`).
    #[serde(default)]
    pub lto_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned top skill order (first 10 non-attribute abilities).
    #[serde(default)]
    pub skill_order: Vec<String>,
    /// Concise, mechanism-grounded Chinese combat playstyle guide (38-68 chars, shown expanded & collapsed).
    #[serde(default)]
    pub guide_zh: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NeutralBuildArchetype {
    /// Stable slug ID: `"neutral:<souvenir_short>"` (e.g. `"neutral:deploy_turrets"`).
    pub id: String,
    /// Underlying neutral souvenir short ID (e.g. `"deploy_turrets"`).
    pub souvenir_short: String,
    /// Concise Chinese short name (`3..=4` chars, e.g. `"基恩炮台"`, `"侧翼机枪"`).
    pub name_zh: String,
    /// Broad role category (`Physical | Magic | Frontline | Support`).
    pub role_archetype: Archetype,
    /// Unbiased R0 DoorPrize clear win rate in percent across all heroes.
    pub r0_win_rate: f32,
    /// Same-hero-adjusted high-difficulty win-rate lift in percentage points.
    pub hero_adj_lift: f32,
    pub sample_n: u32,
    /// Mean Diff-5 clear win rate (%) across all full-6-slot runs in this neutral archetype.
    #[serde(default)]
    pub full6_mean_wr: f32,
    /// Total full-6-slot Diff-5 runs in this neutral archetype.
    #[serde(default)]
    pub full6_n: u32,
    /// Adaptive trap-filtered complete 6-slot kits (`1..=8`, sorted by `win_rate` desc).
    #[serde(default)]
    pub kits: Vec<ArchKit>,
    /// Positive-delta shop-buyable transition items (max 6, default unstarred).
    #[serde(default)]
    pub transitions: Vec<ArchTransitionItem>,
    /// Silent per-item timing distribution (`item_id -> ArchItemTiming`).
    #[serde(default)]
    pub item_timings: BTreeMap<String, ArchItemTiming>,
    /// Per-hero unbiased R0 conditional win rate (`hero_npc -> win_rate_pct`, N >= 15).
    #[serde(default)]
    pub hero_win_rates: BTreeMap<String, f32>,
    /// Conditioned natural single-list item stats (`item_id -> ArchItemStat`).
    #[serde(default)]
    pub item_stats: BTreeMap<String, ArchItemStat>,
    /// Conditioned augment win deltas (`aug_short -> delta_pct`).
    #[serde(default)]
    pub aug_stats: BTreeMap<String, f32>,
    /// Conditioned souvenir win deltas (`souv_short -> delta_pct`).
    #[serde(default)]
    pub souv_stats: BTreeMap<String, f32>,
    /// Conditioned visitor option win deltas (`"Npc:option" -> delta_pct`).
    #[serde(default)]
    pub visitor_stats: BTreeMap<String, f32>,
    /// Conditioned LTO item/relic win deltas (`item_id -> delta_pct`).
    #[serde(default)]
    pub lto_stats: BTreeMap<String, f32>,
    /// Concise, mechanism-grounded Chinese combat playstyle guide (38-68 chars, shown expanded & collapsed).
    #[serde(default)]
    pub guide_zh: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidwayHero {
    pub npc: String,
    pub short: String,
    pub zh: String,
    pub en: String,
    /// Legacy coarse role from tables.json (`front`, `rphys`, `magic`, `heal`)
    pub role: String,
    /// Valid archetypes for this hero (1..=3), ordered by default affinity.
    pub archetypes: Vec<Archetype>,
    /// Data-mined high-difficulty (Diff >= 5) distinct gameplay archetypes (1..=3),
    /// ordered by default priority (highest-WR / primary archetype first).
    #[serde(default)]
    pub build_archetypes: Vec<HeroBuildArchetype>,
    /// Secret Aghanim (The Apex Mage) standalone build archetype, surfaced ONLY after
    /// Stage 1 Rubick is detected (or Tome of Aghanim is held), never auto-switched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aghanim_archetype: Option<HeroBuildArchetype>,
    /// Economy multiplier relative to average hero.
    pub eco: f32,
    /// Base team win-point delta.
    pub team_base: f32,
    /// Hero-specific item win deltas: item_id -> (delta_pct, sample_count)
    pub item_stats: BTreeMap<String, (f32, f32)>,
    /// Hero-specific late completion winrate: item_id -> (winrate_pct, weighted_share)
    pub late_stats: BTreeMap<String, (f32, f32)>,
    /// Hero-specific souvenir win deltas: souv_short -> (delta_pct, sample_count)
    pub souv_stats: BTreeMap<String, (f32, f32)>,
    /// Hero-specific augment win deltas: aug_short -> (delta_pct, sample_count)
    pub aug_stats: BTreeMap<String, (f32, f32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidwayItem {
    pub id: String,
    /// Stable 1-based icon key inside `assets/midway_items.bin` (FPA1 atlas).
    pub icon_id: u16,
    pub category: ItemCategory,
    pub zh: String,
    pub en: String,
    /// Plain-language concise Chinese one-liner (zero blank, zero cryptic 6-char tags).
    pub blurb_zh: String,
    pub cost: i32,
    /// Recipe scroll cost (0 if none).
    pub recipe_cost: i32,
    /// One or more crafting recipes (multi-recipe items have len > 1).
    pub recipes: Vec<Vec<String>>,
    /// Native hero shop pool (empty = universal / special).
    pub heroes: Vec<String>,
    pub sockets: i32,
    pub active: bool,
    pub cooldown: f32,
    /// Combined archetype affinities (`core_archetypes ∪ utility_archetypes`).
    pub archetypes: Vec<Archetype>,
    /// Archetypes where this item is a primary Core item ("出得越多越好 / 核心数值或核心职责").
    #[serde(default)]
    pub core_archetypes: Vec<Archetype>,
    /// Archetypes where this item is a scoped single-point Utility item ("有就行 / 非多多益善").
    #[serde(default)]
    pub utility_archetypes: Vec<Archetype>,
    /// True if boots or upgrades from boots.
    pub is_boots: bool,
}

impl MidwayItem {
    /// Unified recommendable finished-item pool (spec §5.2):
    /// Excludes `special` items and raw base components (`ogre_axe`, `staff_of_wizardry`, etc.),
    /// while explicitly allowing standalone finished items (`aghanims_shard`, `blink`, `ghost`).
    #[inline]
    pub fn is_recommendable(&self) -> bool {
        self.category != ItemCategory::Special
            && (!self.recipes.is_empty()
                || self.id == "item_aghanims_shard"
                || self.id == "item_blink"
                || self.id == "item_ghost")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidwayAffix {
    pub id: String,
    pub short: String,
    pub zh: String,
    pub en: String,
    pub pool: String,
    pub hero: String,
    pub target: String,
    /// Tier 1..=4 representative stat numbers for OCR disambiguation.
    pub tier_vals: Vec<[f32; 5]>,
    pub global_delta: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidwaySouvenir {
    pub id: String,
    pub short: String,
    pub zh: String,
    pub en: String,
    /// Archetypes boosted by this souvenir.
    pub archetypes: Vec<Archetype>,
    pub global_delta: f32,
    pub core_heroes: Vec<String>,
    pub flex_heroes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuraGroup {
    pub key: String,
    pub zh: String,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlapGroup {
    pub key: String,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidwayData {
    pub schema_version: u32,
    pub client_build: String,
    pub heroes: Vec<MidwayHero>,
    pub items: Vec<MidwayItem>,
    pub affixes: Vec<MidwayAffix>,
    pub souvenirs: Vec<MidwaySouvenir>,
    /// Global item win deltas: item_id -> (delta_pct, sample_count)
    pub global_items: BTreeMap<String, (f32, f32)>,
    /// Pairwise hero synergy: "npc_a|npc_b" (sorted) -> (delta_pct, sample_count)
    pub team_pairs: BTreeMap<String, (f32, f32)>,
    pub team_auras: Vec<AuraGroup>,
    pub overlaps: Vec<OverlapGroup>,
    /// Cross-hero high-winrate neutral souvenir build archetypes (e.g. Keen Beacon turrets).
    #[serde(default)]
    pub neutral_archetypes: Vec<NeutralBuildArchetype>,
    /// Empirical `(augment_short -> compatible items)` synergy table for `Item`-pool augments.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub augment_item_synergy: BTreeMap<String, Vec<AugmentItemSynergy>>,
}

/// Fast indexed runtime database for Mode 2 (Midway of Madness).
#[derive(Debug, Clone)]
pub struct MidwayDb {
    pub raw: MidwayData,
    pub hero_by_npc: HashMap<String, usize>,
    pub hero_by_short: HashMap<String, usize>,
    pub item_by_id: HashMap<String, usize>,
    pub item_by_icon: HashMap<u16, usize>,
    pub affix_by_id: HashMap<String, usize>,
    pub affix_by_short: HashMap<String, usize>,
    pub souv_by_id: HashMap<String, usize>,
    pub souv_by_short: HashMap<String, usize>,
}

impl MidwayDb {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let raw: MidwayData =
            serde_json::from_slice(bytes).map_err(|e| format!("Invalid midway_data.json: {e}"))?;
        Ok(Self::from_data(raw))
    }

    pub fn from_data(raw: MidwayData) -> Self {
        let mut hero_by_npc = HashMap::with_capacity(raw.heroes.len());
        let mut hero_by_short = HashMap::with_capacity(raw.heroes.len());
        for (i, h) in raw.heroes.iter().enumerate() {
            hero_by_npc.insert(h.npc.to_ascii_lowercase(), i);
            hero_by_short.insert(h.short.to_ascii_lowercase(), i);
        }

        let mut item_by_id = HashMap::with_capacity(raw.items.len());
        let mut item_by_icon = HashMap::with_capacity(raw.items.len());
        for (i, it) in raw.items.iter().enumerate() {
            item_by_id.insert(it.id.clone(), i);
            item_by_icon.insert(it.icon_id, i);
        }

        let mut affix_by_id = HashMap::with_capacity(raw.affixes.len());
        let mut affix_by_short = HashMap::with_capacity(raw.affixes.len());
        for (i, a) in raw.affixes.iter().enumerate() {
            affix_by_id.insert(a.id.clone(), i);
            affix_by_short.insert(a.short.clone(), i);
        }

        let mut souv_by_id = HashMap::with_capacity(raw.souvenirs.len());
        let mut souv_by_short = HashMap::with_capacity(raw.souvenirs.len());
        for (i, s) in raw.souvenirs.iter().enumerate() {
            souv_by_id.insert(s.id.clone(), i);
            souv_by_short.insert(s.short.clone(), i);
        }

        Self {
            raw,
            hero_by_npc,
            hero_by_short,
            item_by_id,
            item_by_icon,
            affix_by_id,
            affix_by_short,
            souv_by_id,
            souv_by_short,
        }
    }

    pub fn hero(&self, npc_or_short: &str) -> Option<&MidwayHero> {
        let low = npc_or_short.trim().to_ascii_lowercase();
        self.hero_by_npc
            .get(&low)
            .or_else(|| self.hero_by_short.get(&low))
            .and_then(|&i| self.raw.heroes.get(i))
    }

    pub fn item(&self, id: &str) -> Option<&MidwayItem> {
        let canonical = match id {
            "item_boots_of_bearing" => "item_dc_boots_of_bearing",
            "item_tranquil_boots" => "item_dc_tranquil_boots",
            "item_vambrace" => "item_dc_vambrace",
            "item_quickening_charm" => "item_dc_quickening_charm",
            "item_keen_optic" => "item_dc_keen_optic",
            "item_fairy_trinket" => "item_dc_fairy_trinket",
            "item_ballista" => "item_dc_ballista",
            "item_trident" => "item_dc_trident",
            other => other,
        };
        self.item_by_id
            .get(canonical)
            .or_else(|| self.item_by_id.get(id))
            .and_then(|&i| self.raw.items.get(i))
    }

    pub fn item_by_icon(&self, icon_id: u16) -> Option<&MidwayItem> {
        self.item_by_icon
            .get(&icon_id)
            .and_then(|&i| self.raw.items.get(i))
    }

    pub fn affix(&self, id_or_short: &str) -> Option<&MidwayAffix> {
        self.affix_by_id
            .get(id_or_short)
            .or_else(|| self.affix_by_short.get(id_or_short))
            .and_then(|&i| self.raw.affixes.get(i))
    }

    pub fn souvenir(&self, id_or_short: &str) -> Option<&MidwaySouvenir> {
        self.souv_by_id
            .get(id_or_short)
            .or_else(|| self.souv_by_short.get(id_or_short))
            .and_then(|&i| self.raw.souvenirs.get(i))
    }

    /// True if `part` appears anywhere inside `parent`'s crafting recipes.
    pub fn is_component_of(&self, part: &str, parent: &str) -> bool {
        let Some(it) = self.item(parent) else {
            return false;
        };
        it.recipes.iter().flatten().any(|p| p == part || self.is_component_of(part, p))
    }

    /// True if two items conflict (same item, component relationship, double boots, or overlap group).
    pub fn items_clash(&self, a: &str, b: &str) -> bool {
        if a == b || self.is_component_of(a, b) || self.is_component_of(b, a) {
            return true;
        }
        let ba = self.item(a).is_some_and(|i| i.is_boots);
        let bb = self.item(b).is_some_and(|i| i.is_boots);
        if ba && bb {
            return true;
        }
        self.raw.overlaps.iter().any(|g| {
            g.ids.iter().any(|x| x == a) && g.ids.iter().any(|x| x == b)
        })
    }

    /// Returns the aura group key & Chinese label if `item_id` belongs to a unique team aura.
    pub fn aura_group_of(&self, item_id: &str) -> Option<&AuraGroup> {
        self.raw
            .team_auras
            .iter()
            .find(|g| g.ids.iter().any(|x| x == item_id))
    }

    /// Empirical-Bayes shrunk hero + global item win-point delta.
    pub fn item_win_points(&self, hero_npc: &str, item_id: &str) -> (f32, f32) {
        let g = self.raw.global_items.get(item_id).copied().unwrap_or((0.0, 0.0));
        let h = self
            .hero(hero_npc)
            .and_then(|hero| hero.item_stats.get(item_id).copied())
            .unwrap_or((0.0, 0.0));
        let shrink_h = h.1 / (h.1 + 80.0);
        let shrink_g = g.1 / (g.1 + 120.0);
        (g.0 * shrink_g + h.0 * shrink_h, h.1)
    }

    pub fn team_pair_synergy(&self, hero_a: &str, hero_b: &str) -> f32 {
        let (a, b) = if hero_a < hero_b {
            (hero_a, hero_b)
        } else {
            (hero_b, hero_a)
        };
        let key = format!("{a}|{b}");
        let (delta, n) = self.raw.team_pairs.get(&key).copied().unwrap_or((0.0, 0.0));
        delta * (n / (n + 150.0))
    }

    pub fn aug_win_points(&self, hero_npc: &str, affix_short: &str) -> f32 {
        let g = self
            .affix(affix_short)
            .map(|a| a.global_delta)
            .unwrap_or(0.0);
        let h = self
            .hero(hero_npc)
            .and_then(|hero| hero.aug_stats.get(affix_short).copied())
            .map(|(d, n)| d * (n / (n + 40.0)))
            .unwrap_or(0.0);
        g + h
    }

    pub fn souv_win_points(&self, hero_npc: &str, souv_short: &str) -> f32 {
        let g = self
            .souvenir(souv_short)
            .map(|s| s.global_delta)
            .unwrap_or(0.0);
        let h = self
            .hero(hero_npc)
            .and_then(|hero| hero.souv_stats.get(souv_short).copied())
            .map(|(d, n)| d * (n / (n + 60.0)))
            .unwrap_or(0.0);
        g + h
    }

    pub fn is_native_to_hero(&self, item_id: &str, hero_npc: &str) -> bool {
        let Some(it) = self.item(item_id) else {
            return false;
        };
        it.heroes.is_empty() || it.heroes.iter().any(|h| h == hero_npc)
    }

    pub fn hero_build_archetypes(&self, hero_npc: &str) -> &[HeroBuildArchetype] {
        self.hero(hero_npc)
            .map(|h| h.build_archetypes.as_slice())
            .unwrap_or(&[])
    }

    pub fn hero_aghanim_archetype(&self, hero_npc: &str) -> Option<&HeroBuildArchetype> {
        self.hero(hero_npc)
            .and_then(|h| h.aghanim_archetype.as_ref())
    }

    pub fn build_archetype(&self, hero_npc: &str, arch_id: &str) -> Option<&HeroBuildArchetype> {
        if let Some(ag) = self.hero_aghanim_archetype(hero_npc) {
            if ag.id == arch_id {
                return Some(ag);
            }
        }
        let list = self.hero_build_archetypes(hero_npc);
        list.iter()
            .find(|a| a.id == arch_id)
            .or_else(|| list.first())
    }

    pub fn default_build_archetype(&self, hero_npc: &str) -> Option<&HeroBuildArchetype> {
        self.hero_build_archetypes(hero_npc).first()
    }

    pub fn neutral_archetypes(&self) -> &[NeutralBuildArchetype] {
        &self.raw.neutral_archetypes
    }

    pub fn neutral_archetype(&self, arch_id: &str) -> Option<&NeutralBuildArchetype> {
        let short = arch_id.trim().trim_start_matches("neutral:");
        self.raw
            .neutral_archetypes
            .iter()
            .find(|n| n.id == arch_id || n.souvenir_short == short)
    }

    pub fn match_neutral_souvenir_archetype(&self, souv_short: &str) -> Option<&NeutralBuildArchetype> {
        let short = souv_short
            .trim()
            .trim_start_matches("item_dark_carnival_relic_");
        self.raw
            .neutral_archetypes
            .iter()
            .find(|n| n.souvenir_short == short)
    }

    pub fn neutral_hero_win_rate(&self, neutral: &NeutralBuildArchetype, hero_npc: &str) -> f32 {
        neutral
            .hero_win_rates
            .get(hero_npc)
            .copied()
            .unwrap_or(neutral.r0_win_rate)
    }

    pub fn archetype_role(&self, hero_npc: &str, arch_id: &str) -> Archetype {
        if arch_id.starts_with("neutral:") {
            if let Some(n) = self.neutral_archetype(arch_id) {
                return n.role_archetype;
            }
        }
        if let Some(a) = self.build_archetype(hero_npc, arch_id) {
            return a.role_archetype;
        }
        self.hero(hero_npc)
            .and_then(|h| h.archetypes.first().copied())
            .unwrap_or(Archetype::Physical)
    }

    /// Returns the hero-specific archetype ID whose `opening_souvenirs` contains `souv_short`.
    pub fn match_opening_souvenir_archetype(&self, hero_npc: &str, souv_short: &str) -> Option<&str> {
        let short = souv_short
            .trim()
            .trim_start_matches("item_dark_carnival_relic_");
        self.hero_build_archetypes(hero_npc)
            .iter()
            .find(|a| a.opening_souvenirs.iter().any(|s| s == short))
            .map(|a| a.id.as_str())
    }

    /// Archetype-conditioned full item stat (supports both hero & `neutral:<short>` archetypes).
    pub fn arch_item_stat(&self, hero_npc: &str, arch_id: &str, item_id: &str) -> Option<&ArchItemStat> {
        if arch_id.starts_with("neutral:") {
            return self
                .neutral_archetype(arch_id)
                .and_then(|n| n.item_stats.get(item_id));
        }
        self.build_archetype(hero_npc, arch_id)
            .and_then(|a| a.item_stats.get(item_id))
    }

    /// Archetype-conditioned natural item stat (`(natural_score, eq_delta, sample_n)`).
    /// Supports both hero build archetypes and cross-hero `neutral:<short>` archetypes.
    pub fn arch_item_score(&self, hero_npc: &str, arch_id: &str, item_id: &str) -> (f32, f32, f32) {
        if arch_id.starts_with("neutral:") {
            if let Some(n) = self.neutral_archetype(arch_id) {
                if let Some(st) = n.item_stats.get(item_id) {
                    return (st.score, st.eq_delta, st.sample_n as f32);
                }
                return (0.0, 0.0, 0.0);
            }
        }
        if let Some(arch) = self.build_archetype(hero_npc, arch_id) {
            if let Some(st) = arch.item_stats.get(item_id) {
                return (st.score, st.eq_delta, st.sample_n as f32);
            }
            return (0.0, 0.0, 0.0);
        }
        let (pts, runs) = self.item_win_points(hero_npc, item_id);
        (pts, pts, runs)
    }

    /// Archetype-conditioned augment win-point delta (supports hero and `neutral:<short>`).
    pub fn arch_aug_win_points(&self, hero_npc: &str, arch_id: &str, affix_short: &str) -> f32 {
        let short = affix_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        if arch_id.starts_with("neutral:") {
            if let Some(n) = self.neutral_archetype(arch_id) {
                if let Some(&d) = n.aug_stats.get(short) {
                    return d;
                }
            }
        }
        if let Some(arch) = self.build_archetype(hero_npc, arch_id) {
            if let Some(&d) = arch.aug_stats.get(short) {
                return d;
            }
        }
        self.aug_win_points(hero_npc, short)
    }

    /// Archetype-conditioned souvenir win-point delta (supports hero and `neutral:<short>`).
    pub fn arch_souv_win_points(&self, hero_npc: &str, arch_id: &str, souv_short: &str) -> f32 {
        let short = souv_short
            .trim()
            .trim_start_matches("item_dark_carnival_relic_");
        if arch_id.starts_with("neutral:") {
            if let Some(n) = self.neutral_archetype(arch_id) {
                if let Some(&d) = n.souv_stats.get(short) {
                    return d;
                }
            }
        }
        if let Some(arch) = self.build_archetype(hero_npc, arch_id) {
            if let Some(&d) = arch.souv_stats.get(short) {
                return d;
            }
        }
        self.souv_win_points(hero_npc, short)
    }

    /// Archetype-conditioned top skill order (first 10 non-attribute abilities).
    pub fn arch_skill_order(&self, hero_npc: &str, arch_id: &str) -> Option<&[String]> {
        let arch = if arch_id.starts_with("neutral:") {
            self.default_build_archetype(hero_npc)?
        } else {
            self.build_archetype(hero_npc, arch_id)?
        };
        if arch.skill_order.is_empty() {
            None
        } else {
            Some(&arch.skill_order)
        }
    }

    /// Return the mechanism-grounded Chinese combat playstyle guide for `(hero_npc, arch_id)`.
    pub fn archetype_guide_zh(&self, hero_npc: &str, arch_id: &str) -> &str {
        if arch_id.starts_with("neutral:") {
            if let Some(n) = self.neutral_archetype(arch_id) {
                return n.guide_zh.as_str();
            }
        }
        if let Some(a) = self.build_archetype(hero_npc, arch_id) {
            return a.guide_zh.as_str();
        }
        ""
    }

    /// Adaptive trap-filtered Diff-5 complete 6-slot kits for `(hero_npc, arch_id)`.
    pub fn arch_kits(&self, hero_npc: &str, arch_id: &str) -> &[ArchKit] {
        if arch_id.starts_with("neutral:") {
            return self
                .neutral_archetype(arch_id)
                .map(|n| n.kits.as_slice())
                .unwrap_or(&[]);
        }
        self.build_archetype(hero_npc, arch_id)
            .map(|a| a.kits.as_slice())
            .unwrap_or(&[])
    }

    /// Positive-delta shop-buyable transition items for `(hero_npc, arch_id)`.
    pub fn arch_transitions(&self, hero_npc: &str, arch_id: &str) -> &[ArchTransitionItem] {
        if arch_id.starts_with("neutral:") {
            return self
                .neutral_archetype(arch_id)
                .map(|n| n.transitions.as_slice())
                .unwrap_or(&[]);
        }
        self.build_archetype(hero_npc, arch_id)
            .map(|a| a.transitions.as_slice())
            .unwrap_or(&[])
    }

    /// Silent per-item timing distribution for backend tie-breaking only.
    pub fn arch_item_timing(
        &self,
        hero_npc: &str,
        arch_id: &str,
        item_id: &str,
    ) -> Option<&ArchItemTiming> {
        if arch_id.starts_with("neutral:") {
            return self
                .neutral_archetype(arch_id)
                .and_then(|n| n.item_timings.get(item_id));
        }
        self.build_archetype(hero_npc, arch_id)
            .and_then(|a| a.item_timings.get(item_id))
    }

    /// Empirical cross-archetype average timing for `item_id` across all Diff-5 hero archetypes.
    pub fn global_item_timing(&self, item_id: &str) -> Option<ArchItemTiming> {
        let mut n = 0usize;
        let (mut p25_sum, mut p50_sum, mut p75_sum) = (0.0f32, 0.0f32, 0.0f32);
        let (mut early_sum, mut mid_sum, mut late_sum) = (0.0f32, 0.0f32, 0.0f32);
        for h in &self.raw.heroes {
            for a in &h.build_archetypes {
                if let Some(t) = a.item_timings.get(item_id) {
                    n += 1;
                    p25_sum += t.p25_round as f32;
                    p50_sum += t.p50_round as f32;
                    p75_sum += t.p75_round as f32;
                    early_sum += t.early_wr;
                    mid_sum += t.mid_wr;
                    late_sum += t.late_wr;
                }
            }
        }
        if n == 0 {
            return None;
        }
        let nf = n as f32;
        Some(ArchItemTiming {
            p25_round: (p25_sum / nf).round().clamp(1.0, 15.0) as u8,
            p50_round: (p50_sum / nf).round().clamp(1.0, 15.0) as u8,
            p75_round: (p75_sum / nf).round().clamp(1.0, 15.0) as u8,
            early_wr: early_sum / nf,
            mid_wr: mid_sum / nf,
            late_wr: late_sum / nf,
        })
    }

    /// Data-driven gate for late-scaling antiques (e.g. Ballista, Watcher's Gaze, Arcanist's Armor):
    /// returns `true` ONLY when empirical Diff-5 `item_timings` proves BOTH:
    /// 1. Global cross-archetype consensus confirms the item is genuinely late-scaling
    ///    (`global.p50_round >= 10 && global.late_wr >= global.early_wr + 2.0`, immune to small-n
    ///    single-archetype noise such as 7-game Devil's Will samples), AND
    /// 2. Current `round` (`1..14`) is clearly earlier than the effective archetype/global power spike
    ///    (`eff_p50 >= 10 && round + 2 < eff_p50`).
    /// Early-spike antiques (e.g. Devil's Will `early_wr > late_wr`, Treads of Ermacor / Force Boots `p50 <= 9`)
    /// always return `false` and continue prompting immediate purchase.
    pub fn is_early_for_late_antique(
        &self,
        hero_npc: &str,
        arch_id: &str,
        item_id: &str,
        round: i32,
    ) -> bool {
        if round <= 0 || round >= 14 {
            return false;
        }
        let Some(global) = self.global_item_timing(item_id) else {
            return false;
        };
        if global.p50_round < 10 || global.late_wr < global.early_wr + 2.0 {
            return false;
        }
        let eff_p50 = self
            .arch_item_timing(hero_npc, arch_id, item_id)
            .map(|t| t.p50_round)
            .unwrap_or(global.p50_round);
        eff_p50 >= 10 && round + 2 < eff_p50 as i32
    }

    /// Archetype-conditioned Diff-5 visitor option win-rate delta (`"Npc:option"`).
    pub fn arch_visitor_delta(
        &self,
        hero_npc: &str,
        arch_id: &str,
        npc: &str,
        option: &str,
    ) -> Option<f32> {
        let key = format!("{npc}:{option}");
        if arch_id.starts_with("neutral:") {
            return self
                .neutral_archetype(arch_id)
                .and_then(|n| n.visitor_stats.get(&key).copied());
        }
        self.build_archetype(hero_npc, arch_id)
            .and_then(|a| a.visitor_stats.get(&key).copied())
    }

    /// Archetype-conditioned Diff-5 LTO item/relic win-rate delta.
    pub fn arch_lto_delta(&self, hero_npc: &str, arch_id: &str, item_id: &str) -> Option<f32> {
        if arch_id.starts_with("neutral:") {
            return self
                .neutral_archetype(arch_id)
                .and_then(|n| n.lto_stats.get(item_id).copied());
        }
        self.build_archetype(hero_npc, arch_id)
            .and_then(|a| a.lto_stats.get(item_id).copied())
    }

    /// Empirical `(augment x item)` synergy entries for an `Item`-pool affix short ID.
    pub fn augment_item_synergies(&self, affix_short: &str) -> &[AugmentItemSynergy] {
        let short = affix_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        self.raw
            .augment_item_synergy
            .get(short)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Empirical synergy entry for a specific `(affix_short, item_id)` pair.
    pub fn augment_item_synergy(
        &self,
        affix_short: &str,
        item_id: &str,
    ) -> Option<&AugmentItemSynergy> {
        let canonical = self.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        self.augment_item_synergies(affix_short)
            .iter()
            .find(|e| e.item_id == canonical)
    }
}
