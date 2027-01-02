use crate::core::i18n::{tr, Language, UiKey};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Fixed atlas icon ID in `assets/midway_items.bin` reserved for the official generic recipe scroll (`ui.recipe`).
pub const RECIPE_SCROLL_ICON_ID: u16 = 9000;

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

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Archetype::Physical => tr(lang, UiKey::CatPhysical),
            Archetype::Magic => tr(lang, UiKey::CatMagic),
            Archetype::Frontline => tr(lang, UiKey::CatFrontline),
            Archetype::Support => tr(lang, UiKey::CatSupport),
        }
    }

    pub fn zh(self) -> &'static str {
        self.label(Language::ZhCn)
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

/// Unfinished stepping-stone / low-tier early transition items that must NOT clutter the primary
/// Core column OR enter graduate 6-slot kit representatives (single source of truth shared by
/// runtime `recommend.rs` and offline/live baker `xtask/src/midway_n5.rs`).
pub const CORE_STEPPING_STONES: &[&str] = &[
    "item_lesser_crit",
    "item_maelstrom",
    "item_dragon_lance",
    "item_yasha",
    "item_kaya",
    "item_sange",
    "item_bracer",
    "item_null_talisman",
    "item_wraith_band",
    "item_falcon_blade",
    "item_soul_ring",
    "item_buckler",
    "item_headdress",
    "item_ring_of_basilius",
    "item_pavise",
    "item_vanguard",
    "item_veil_of_discord",
    "item_mekansm",
    "item_ancient_janggo",
    "item_mask_of_madness",
    "item_aether_lens",
    "item_phylactery",
    "item_witch_blade",
    "item_meteor_hammer",
    "item_dagon",
    "item_dagon_2",
    "item_dagon_3",
    "item_dagon_4",
    "item_necronomicon",
    "item_necronomicon_2",
    "item_necronomicon_3",
    "item_specialists_array",
    "item_dc_quickening_charm",
    "item_dc_vambrace",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemCategory {
    Normal,
    Antique,
    Special,
}

/// Four-tier Diff-5 economic priority tier for a 6-slot kit or starred item set.
/// Derived from empirical equal-wealth win-rate delta, pick rate, completion p50 round,
/// and the real Diff-5 R13 median 22,000g economy envelope (`T0+T1 <= 19,500g`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KitTier {
    /// Early-game foundation (0..=1 item, `p50_round <= 3 && cost <= 2200g`).
    T0,
    /// Core must-have build enablers & core antiques (2..=3 items, `T0 + T1 <= 19,500g`).
    T1,
    /// Mid-late power escalators (cumulative budget up to `25,000g`).
    T2,
    /// Late luxury slot fillers (overflow beyond `25,000g`).
    T3,
}

/// Three-tier skill clustering for an archetype's augment pool, used to model Valve's
/// `m_flWeightBonusPerAffix` (+0.25) snowballing vs. off-build pool pollution.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillAffinity {
    /// Primary driving skill(s) for this archetype (1..=2 skills) — positive snowball bonus.
    CoreSkill,
    /// Neutral/supportive skill or universal positive affix — direct combat value only.
    #[default]
    SupportSkill,
    /// Voluntary general hero trade augment (e.g. `EventNPC` Ancient augments) — never causes skill-pool pollution.
    General,
    /// Off-build or negative-EV hero skill — pollutes future augment rolls.
    OffBuildSkill,
}

/// Per-archetype skill affinity profile clustered from `midway_data.json` `aug_stats`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchSkillProfile {
    /// Top 1..=2 core driving skills as `(skill_target_id, rank_weight)` (`#1 => 1.0`, `#2 => 0.7`).
    pub core_skills: Vec<(String, f32)>,
    /// Positive supportive skills for this archetype.
    pub support_skills: Vec<String>,
    /// Off-build / pollution skills for this archetype.
    pub off_build_skills: Vec<String>,
}

impl ArchSkillProfile {
    /// Classify a skill target ID (`affix.target`) into `(SkillAffinity, core_rank_weight)`.
    pub fn classify_skill(&self, skill_target: &str) -> (SkillAffinity, f32) {
        if let Some((_, w)) = self.core_skills.iter().find(|(s, _)| s == skill_target) {
            return (SkillAffinity::CoreSkill, *w);
        }
        if self.off_build_skills.iter().any(|s| s == skill_target) {
            return (SkillAffinity::OffBuildSkill, 0.0);
        }
        (SkillAffinity::SupportSkill, 0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchItemStat {
    /// Cleared-run share inside this archetype (`C(h,A,it) / C(h,A)` in `0.0..=1.0`).
    pub pick_rate: f32,
    /// Cleared-run sample count `C(h,A,it)` inside this archetype.
    pub sample_n: u32,
    /// Counterfactual missing-item win-rate drop `D_arch` in `[-0.5, +0.5]` (probability scale).
    #[serde(default)]
    pub miss_drop: f32,
    /// Effective Mantel-Haenszel sample size `floor(U_arch)` backing `miss_drop`.
    #[serde(default)]
    pub miss_eff_n: u32,
}

/// Complete 6-slot Diff-5 cleared-run build kit family (4/6 overlap clustered, role-pure).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchKit {
    /// Official 6-slot representative build (boots -> antiques -> core by cost desc).
    pub items: [String; 6],
    /// Share of full-6 cleared runs in this archetype (`0.0..=100.0`).
    pub pick_pct: f32,
    /// Full-6 cleared-run sample count `C6(K)` in this archetype.
    pub sample_n: u32,
    /// Up to 3 most common swap items within this family (valid shop items in `items` table).
    #[serde(default)]
    pub flex_items: Vec<String>,
    /// Per-slot Kit-LOO counterfactual win-rate drop `D_kit` aligned with `items` (len 6 when baked).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slot_miss_drop: Vec<f32>,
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

/// Empirical `(augment x item)` cleared-run socket synergy baked from Diff 5+ clears.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AugmentItemSynergy {
    pub item_id: String,
    /// Share of cleared-run sockets of this augment placed on `item_id` (`0.0..=100.0`).
    pub pick_pct: f32,
    /// Cleared-run socket sample count.
    pub sample_n: u32,
}

/// Empirical multi-copy stacking profile for an augment baked from Diff 5+ runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AffixStackStat {
    /// Highest copy count observed in cleared D5+ runs (`1` = effectively non-stacking).
    pub max_effective_stacks: u8,
    /// Marginal value decay factor for a 2nd+ copy (`0.0..=1.0`; `1.0` = full value, `< 0.95` = diminishing returns).
    pub stack_decay: f32,
    /// EB-shrunk win-rate delta (percentage points) of holding 2+ copies vs 1 copy.
    pub multi_wr_delta: f32,
    /// Share (%) of cleared holders carrying 2+ copies.
    pub multi_share_pct: f32,
}

/// Official primary attribute (`"str" | "agi" | "int" | "uni"`) for all 31 Midway heroes
/// (single source of truth matching `mom_data/tables.json["PRIMARY"]`).
pub fn hero_primary_attr(hero_npc: &str) -> &'static str {
    let short = hero_npc.trim().trim_start_matches("npc_dota_hero_");
    match short {
        "legion_commander" | "largo" | "shredder" | "mars" | "kunkka" | "axe" | "dawnbreaker"
        | "spirit_breaker" => "str",
        "hoodwink" | "sniper" | "gyrocopter" | "troll_warlord" | "arc_warden" | "kez" | "ursa" => {
            "agi"
        }
        "dark_seer" | "oracle" | "muerta" | "lina" | "keeper_of_the_light" | "crystal_maiden" => {
            "int"
        }
        "marci" | "venomancer" | "windrunner" | "mirana" | "snapfire" | "void_spirit" | "bex"
        | "dazzle" | "techies" | "invoker" => "uni",
        _ => "uni",
    }
}

/// Parse a Splashy swap option key (`(plunge|splash)_{gain}_{lose}` or full affix ID) into
/// `(is_plunge, gain_attr, lose_attr)` where attrs are `"str" | "agi" | "int"`.
pub fn parse_splashy_swap(opt: &str) -> Option<(bool, &'static str, &'static str)> {
    let s = opt
        .trim()
        .to_ascii_lowercase();
    let s = s
        .strip_prefix("item_dark_carnival_affix_event_npc_splashy_")
        .unwrap_or(&s);
    let (is_plunge, rest) = if let Some(r) = s.strip_prefix("plunge_") {
        (true, r)
    } else {
        let r = s.strip_prefix("splash_")?;
        (false, r)
    };
    let (g, l) = rest.split_once('_')?;
    let norm_attr = |a: &str| match a {
        "str" => Some("str"),
        "agi" => Some("agi"),
        "int" => Some("int"),
        _ => None,
    };
    Some((is_plunge, norm_attr(g)?, norm_attr(l)?))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeroBuildArchetype {
    /// Stable slug ID (e.g. `"kunkka_magic_ship"`, `"hoodwink_phys_acorn"`).
    pub id: String,
    /// Concise Chinese short name (`3..=4` chars, e.g. `"法系鬼船"`, `"物理水刀"`).
    pub name_zh: String,
    /// Broad role category (`Physical | Magic | Frontline | Support`).
    pub role_archetype: Archetype,
    /// Cleared-run share within this hero (`round1(100 * C(h,A) / sum C(h,A'))`).
    #[serde(default, alias = "win_rate")]
    pub clear_share: f32,
    /// Cleared-run sample count `C(h,A)`.
    pub sample_n: u32,
    /// Total full-6-slot Diff-5 cleared runs `C6(h,A)` in this archetype.
    #[serde(default)]
    pub full6_n: u32,
    /// Complete 6-slot cleared-run kits (`1..=8`, sorted by `sample_n` desc).
    #[serde(default)]
    pub kits: Vec<ArchKit>,
    /// Transition items (retained for schema compatibility; hidden in UI).
    #[serde(default)]
    pub transitions: Vec<ArchTransitionItem>,
    /// Silent per-item timing distribution (`item_id -> ArchItemTiming`).
    #[serde(default)]
    pub item_timings: BTreeMap<String, ArchItemTiming>,
    /// Core opening DoorPrize souvenirs (short IDs) that trigger a ONE-TIME auto-switch.
    #[serde(default)]
    pub opening_souvenirs: Vec<String>,
    /// Conditional cleared share (%) for each souvenir in `opening_souvenirs`.
    #[serde(default, alias = "opening_souvenir_wr")]
    pub opening_souvenir_share: BTreeMap<String, f32>,
    /// Conditional cleared count `C(h,A|dp=s)` for each opening souvenir.
    #[serde(default)]
    pub opening_souvenir_n: BTreeMap<String, u32>,
    /// Archetype-conditioned cleared-run item stats (`item_id -> ArchItemStat`, all `C >= 1`).
    #[serde(default)]
    pub item_stats: BTreeMap<String, ArchItemStat>,
    /// Archetype-conditioned augment cleared-run share (`aug_short -> S_aug in 0..=100`).
    #[serde(default)]
    pub aug_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned equal-wealth (`diff x net_worth`) Mantel-Haenszel + Hierarchical EB
    /// causal win-rate lift in percentage points (`aug_short -> eb_lift_arch`, prior `k = 25.0`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aug_win_deltas: BTreeMap<String, f32>,
    /// Archetype-conditioned souvenir cleared-run share (`souv_short -> S_souv in 0..=100`).
    #[serde(default)]
    pub souv_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned visitor option scores (`"Npc:option" -> score`).
    #[serde(default)]
    pub visitor_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned LTO item/relic scores (`item_id -> score`).
    #[serde(default)]
    pub lto_stats: BTreeMap<String, f32>,
    /// Archetype-conditioned top cleared-run skill order (first 10 non-attribute abilities).
    #[serde(default)]
    pub skill_order: Vec<String>,
    /// Concise, mechanism-grounded Chinese combat playstyle guide (38-68 chars, shown expanded & collapsed).
    #[serde(default)]
    pub guide_zh: String,
}

/// Per-hero specialized override inside a neutral souvenir archetype (`hero_npc × neutral_souvenir`).
/// Eliminates cross-role support-kit hijacking (e.g. Mirana/Lina receiving KotL/Oracle Ristul's Devotion).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HeroNeutralOverride {
    /// Cleared-run sample count `C(hero, neutral)`.
    #[serde(default)]
    pub sample_n: u32,
    /// Full-6-slot cleared-run sample count `C6(hero, neutral)`.
    #[serde(default)]
    pub full6_n: u32,
    /// Hero-specific complete 6-slot kits (`1..=5`, sorted by ERC / `pick_pct` DESC).
    #[serde(default)]
    pub kits: Vec<ArchKit>,
    /// Hero-specific item stats (`item_id -> ArchItemStat`).
    #[serde(default)]
    pub item_stats: BTreeMap<String, ArchItemStat>,
    /// Hero-specific augment cleared-run share (`aug_short -> S_aug in 0..=100`).
    #[serde(default)]
    pub aug_stats: BTreeMap<String, f32>,
    /// Hero-specific equal-wealth Mantel-Haenszel + Hierarchical EB causal win-rate lift (pp).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aug_win_deltas: BTreeMap<String, f32>,
    /// Hero-specific souvenir cleared-run share (`souv_short -> S_souv in 0..=100`).
    #[serde(default)]
    pub souv_stats: BTreeMap<String, f32>,
    /// Hero-specific silent item completion timings (`item_id -> ArchItemTiming`).
    #[serde(default)]
    pub item_timings: BTreeMap<String, ArchItemTiming>,
    /// Hero-specific top skill order (first 10 non-attribute abilities).
    #[serde(default)]
    pub skill_order: Vec<String>,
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
    /// Overall cleared-run holding rate (%) across all heroes.
    #[serde(default, alias = "r0_win_rate")]
    pub clear_share: f32,
    /// Cleared-run sample count `C(N)`.
    pub sample_n: u32,
    /// Total full-6-slot Diff-5 cleared runs `C6(N)` in this neutral archetype.
    #[serde(default)]
    pub full6_n: u32,
    /// Complete 6-slot cleared-run kits (`1..=8`, sorted by `sample_n` desc).
    #[serde(default)]
    pub kits: Vec<ArchKit>,
    /// Transition items (retained for schema compatibility; hidden in UI).
    #[serde(default)]
    pub transitions: Vec<ArchTransitionItem>,
    /// Silent per-item timing distribution (`item_id -> ArchItemTiming`).
    #[serde(default)]
    pub item_timings: BTreeMap<String, ArchItemTiming>,
    /// Per-hero cleared-run holding rate (`hero_npc -> clear_share_pct`).
    #[serde(default, alias = "hero_win_rates")]
    pub hero_clear_shares: BTreeMap<String, f32>,
    /// Per-hero cleared-run holding count (`hero_npc -> C(h, N)`).
    #[serde(default)]
    pub hero_clear_counts: BTreeMap<String, u32>,
    /// Conditioned cleared-run item stats (`item_id -> ArchItemStat`, all `C >= 1`).
    #[serde(default)]
    pub item_stats: BTreeMap<String, ArchItemStat>,
    /// Conditioned augment cleared-run share (`aug_short -> S_aug in 0..=100`).
    #[serde(default)]
    pub aug_stats: BTreeMap<String, f32>,
    /// Conditioned equal-wealth Mantel-Haenszel + Hierarchical EB causal win-rate lift (pp).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aug_win_deltas: BTreeMap<String, f32>,
    /// Conditioned souvenir cleared-run share (`souv_short -> S_souv in 0..=100`).
    #[serde(default)]
    pub souv_stats: BTreeMap<String, f32>,
    /// Conditioned visitor option scores (`"Npc:option" -> score`).
    #[serde(default)]
    pub visitor_stats: BTreeMap<String, f32>,
    /// Conditioned LTO item/relic scores (`item_id -> score`).
    #[serde(default)]
    pub lto_stats: BTreeMap<String, f32>,
    /// Concise, mechanism-grounded Chinese combat playstyle guide (38-68 chars, shown expanded & collapsed).
    #[serde(default)]
    pub guide_zh: String,
    /// Per-hero specialized kits, stats, timings, and skill order (`hero_npc -> HeroNeutralOverride`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_hero: BTreeMap<String, HeroNeutralOverride>,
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
    /// ordered by cleared-run count DESC (`#1` default).
    #[serde(default)]
    pub build_archetypes: Vec<HeroBuildArchetype>,
    /// Secret Aghanim (The Apex Mage) standalone build archetype, surfaced ONLY after
    /// Stage 1 Rubick is detected (or Tome of Aghanim is held), never auto-switched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aghanim_archetype: Option<HeroBuildArchetype>,
    /// Economy multiplier relative to average hero.
    pub eco: f32,
    /// High-difficulty cleared-run count `C(h)`.
    #[serde(default)]
    pub clear_count: u32,
    /// High-difficulty cleared-run share `S(h) = round1(100 * C(h) / P_clear)`.
    #[serde(default)]
    pub clear_share: f32,
    /// Difficulty-stratified Mantel-Haenszel EB-shrunk winrate residual (percentage points)
    /// blended with `win_model` team prior across ALL (win + loss) high-difficulty runs.
    #[serde(default)]
    pub mh_win_delta: f32,
    /// Total high-difficulty runs (win + loss) backing `mh_win_delta`.
    #[serde(default)]
    pub total_runs: u32,
    /// Hero-specific cleared-run item stats: `item_id -> (clear_share_pct, clear_count)`
    pub item_stats: BTreeMap<String, (f32, f32)>,
    /// Hero-specific late completion stats: `item_id -> (clear_share_pct, weighted_share)`
    pub late_stats: BTreeMap<String, (f32, f32)>,
    /// Hero-specific cleared-run souvenir stats: `souv_short -> (clear_share_pct, clear_count)`
    pub souv_stats: BTreeMap<String, (f32, f32)>,
    /// Hero-specific cleared-run augment stats: `aug_short -> (clear_share_pct, clear_count)`
    pub aug_stats: BTreeMap<String, (f32, f32)>,
}

#[inline]
fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

/// Exact Eldritch curse affix predicate (NEVER matches hero Bex's `bex_eldritch_grasp_*` skill affixes).
#[inline]
pub fn is_eldritch_curse_affix_id(id: &str) -> bool {
    id.starts_with("item_dark_carnival_affix_eldritch_")
        || id.starts_with("eldritch_")
        || id == "item_affix_gear_eldritch"
}

/// Structured official panel stats & passive values baked from `mom_data/items.json`
/// for all 199 Midway of Madness items (strips out active-skill premiums like Scepter upgrade / Refresher / BKB).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ItemStats {
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub damage: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub str_: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub agi: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub int_: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub all_stats: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub attack_speed: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub armor: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub magic_resist: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub health: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub mana: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub health_regen: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub mana_regen: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub move_speed: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub move_speed_pct: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub evasion: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub spell_amp: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub cast_range: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub status_resist: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub lifesteal: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub spell_lifesteal: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub manacost_reduction: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub cooldown_reduction: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub crit_chance: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub crit_mult: f32,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub corruption_armor: f32,
    /// Equivalent gold value of scaling DPS passives (crit, armor corruption, cleave, chain lightning, burn, echo strike).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub passive_dps_gold: f32,
    /// Equivalent gold value of scaling utility passives (auras, attack range, block, regen amp, slow/restoration reduction).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub passive_util_gold: f32,
}

impl ItemStats {
    pub fn phys_gold_value(&self) -> f32 {
        self.damage * 42.0
            + self.attack_speed * 22.0
            + (self.agi + self.all_stats * 0.7) * 55.0
            + self.lifesteal * 45.0
            + self.passive_dps_gold
    }

    pub fn magic_gold_value(&self) -> f32 {
        (self.int_ + self.all_stats * 0.7) * 50.0
            + self.spell_amp * 140.0
            + self.cast_range * 5.5
            + self.cooldown_reduction * 120.0
            + self.manacost_reduction * 45.0
            + self.spell_lifesteal * 55.0
            + self.mana_regen * 110.0
            + self.mana * 1.4
    }

    pub fn tank_gold_value(&self) -> f32 {
        (self.str_ + self.all_stats * 0.7) * 55.0
            + self.armor * 120.0
            + self.magic_resist * 42.0
            + self.health * 2.2
            + self.health_regen * 65.0
            + self.evasion * 48.0
            + self.status_resist * 55.0
            + self.passive_util_gold
    }

    pub fn general_gold_value(&self) -> f32 {
        self.all_stats * 95.0
            + (self.str_ + self.agi + self.int_) * 55.0
            + self.damage * 42.0
            + self.attack_speed * 22.0
            + self.armor * 120.0
            + self.magic_resist * 42.0
            + self.health * 2.2
            + self.mana * 1.2
            + self.health_regen * 65.0
            + self.mana_regen * 110.0
            + self.move_speed * 10.0
            + self.move_speed_pct * 35.0
            + self.evasion * 48.0
            + self.spell_amp * 140.0
            + self.cast_range * 5.5
            + self.status_resist * 55.0
            + self.lifesteal * 45.0
            + self.spell_lifesteal * 55.0
            + self.manacost_reduction * 45.0
            + self.cooldown_reduction * 120.0
            + self.passive_dps_gold
            + self.passive_util_gold
    }

    pub fn role_gold_value(&self, role: Archetype) -> f32 {
        match role {
            Archetype::Physical => {
                self.phys_gold_value() * 1.0
                    + self.tank_gold_value() * 0.22
                    + self.magic_gold_value() * 0.12
            }
            Archetype::Magic => {
                self.magic_gold_value() * 1.0
                    + self.tank_gold_value() * 0.30
                    + self.phys_gold_value() * 0.12
            }
            Archetype::Frontline => {
                self.tank_gold_value() * 1.0
                    + self.phys_gold_value() * 0.40
                    + self.magic_gold_value() * 0.25
            }
            Archetype::Support => {
                self.magic_gold_value() * 0.70
                    + self.tank_gold_value() * 0.75
                    + self.phys_gold_value() * 0.20
            }
        }
    }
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
    /// True for toggle-only items (e.g. Armlet, Radiance, Berserker's Sabatons) that have no timed active.
    #[serde(default)]
    pub is_toggle: bool,
    /// Official Valve `DOTA_ABILITY_BEHAVIOR_*` string from `mom_data/items.json`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub behavior: String,
    /// Official mana cost (0 if none).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub mana_cost: f32,
    /// True when `!active && !is_toggle && cooldown > 0.0` (automatically extracted from official data).
    #[serde(default)]
    pub has_passive_cd: bool,
    /// True when any value in `mom_data/items.json` has `affected_by_aoe_increase == 1`.
    #[serde(default)]
    pub is_aoe_scalable: bool,
    /// Structured official panel stats & passive values.
    #[serde(default)]
    pub stats: ItemStats,
    /// True gold-equivalent value of stats & passives that scale with `item_stat_bonus` (`+50%`),
    /// stripping out non-scaling active premiums (Scepter upgrade, Refresher reset, BKB Avatar, etc.).
    #[serde(default)]
    pub stat_passive_gold_value: f32,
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

    /// Role-weighted real panel stat + passive gold value (falls back to `stat_passive_gold_value`
    /// or minimal cost fallback only for synthetic test items with empty stats).
    #[inline]
    pub fn stat_passive_gold_value_for_role(&self, role: Archetype) -> f32 {
        let role_val = self.stats.role_gold_value(role);
        let gen_val = self.stat_passive_gold_value.max(self.stats.general_gold_value());
        if gen_val > 1.0 {
            // Blend 75% role-weighted stat/passive value + 25% general stat/passive value
            (role_val * 0.75 + gen_val * 0.25).max(1.0)
        } else {
            // Synthetic test DB fallback (unbaked items)
            (self.cost.max(0) as f32 * if self.active && !self.is_toggle { 0.55 } else { 0.85 }).max(1.0)
        }
    }

    /// Single-source-of-truth legality predicate for socketing `affix_short` into this item.
    /// Prevents pure passive or toggle items (e.g. Ballista, Armlet, Radiance, Power Treads)
    /// from ever receiving `item_active_bonus`.
    pub fn is_legal_for_affix(&self, affix_short: &str) -> bool {
        if self.sockets <= 0 {
            return false;
        }
        match affix_short {
            "item_active_bonus" => self.active && self.cooldown > 0.0 && !self.is_toggle,
            "item_extra_charge" => {
                (self.active && self.cooldown > 0.0 && !self.is_toggle)
                    || crate::core::midway::augment::is_passive_charge_synergy_item(&self.id)
            }
            "item_stat_bonus" => self.sockets > 0,
            "support_all" | "support_adjacent" => self.sockets >= 2,
            _ => true,
        }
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

impl MidwayAffix {
    /// True when this affix augments an Aghanim's Shard-granted ability.
    pub fn requires_shard(&self) -> bool {
        self.pool == "Shard"
    }

    /// True when this affix augments an Aghanim's Scepter-granted ability.
    pub fn requires_scepter(&self) -> bool {
        self.pool == "Scepter"
    }

    /// Lowest rarity tier index (`0=Common`, `1=Uncommon`, `2=Rare`, `3=Legendary`)
    /// with a non-zero value across `tier_vals`.
    pub fn starting_tier_idx(&self) -> Option<u8> {
        let mut best: Option<u8> = None;
        for row in &self.tier_vals {
            for (idx, &val) in row.iter().take(4).enumerate() {
                if val.is_finite() && val != 0.0 {
                    let i = idx as u8;
                    best = Some(match best {
                        Some(prev) => prev.min(i),
                        None => i,
                    });
                    break;
                }
            }
        }
        best
    }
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
    /// Empirical multi-copy stacking profile per augment short ID (`max_effective_stacks`, `stack_decay`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub affix_stack_stats: BTreeMap<String, AffixStackStat>,
    /// Canonical icon key (`ability_id`, `item_affix_id`, `souvenir_id`) -> `u16` ID inside `assets/midway_aug_icons.bin`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aug_icon_index: BTreeMap<String, u16>,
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

/// 20 zero-waveclear control / pure-utility / zero-damage skills that must NEVER be recommended
/// at Lv1 (Wave 1-1) in Midway of Madness (bare slugs without `_dc` suffix).
pub const LV1_FORBIDDEN_SKILLS: &[&str] = &[
    "arc_warden_magnetic_field",
    "axe_berserkers_call",
    "crystal_maiden_brilliance_aura",
    "dark_seer_vacuum",
    "dark_seer_surge",
    "dazzle_shallow_grave",
    "hoodwink_scurry",
    "keeper_of_the_light_blinding_light",
    "keeper_of_the_light_chakra_magic",
    "kunkka_x_marks_the_spot",
    "largo_croak_of_genius",
    "legion_commander_press_the_attack",
    "lina_fiery_soul",
    "mirana_arrow",
    "oracle_fates_edict",
    "shredder_reactive_armor",
    "sniper_take_aim",
    "spirit_breaker_bulldoze",
    "spirit_breaker_charge_of_darkness",
    "windrunner_shackleshot",
];

/// Pure passives / non-Lv1-priority skills that may be maxed first by Lv7 (`Lv2+`) but must NOT
/// overwrite a valid active wave-clear Lv1 opener under Axiom 3.
pub const LV1_NON_PRIORITY_PASSIVES: &[&str] = &[
    "dawnbreaker_luminosity",
    "legion_commander_moment_of_courage",
    "lina_fiery_soul",
    "marci_bodyguard",
    "muerta_gunslinger",
    "sniper_headshot",
    "troll_warlord_fervor",
];

#[inline]
pub fn bare_skill_slug(skill_id: &str) -> &str {
    skill_id.strip_suffix("_dc").unwrap_or(skill_id)
}

#[inline]
pub fn is_lv1_forbidden_skill(skill_id: &str) -> bool {
    LV1_FORBIDDEN_SKILLS.contains(&bare_skill_slug(skill_id))
}

#[inline]
pub fn is_lv1_non_priority_passive(skill_id: &str) -> bool {
    LV1_NON_PRIORITY_PASSIVES.contains(&bare_skill_slug(skill_id))
}

/// Exact mapping from build archetype ID to its bound signature basic skill (Q/W/E bare slug).
/// Uses exact `match` arms to avoid substring collisions (e.g. `troll_warlord_fervor_3` is
/// Berserker's Rage, whereas `troll_warlord_fervor` is Fervor).
pub fn explicit_arch_signature_basic_skill(arch_id: &str) -> Option<&'static str> {
    match arch_id {
        "arc_warden_arc_warden_magnetic" => Some("arc_warden_magnetic_field"),
        "arc_warden_arc_warden_spark" => Some("arc_warden_spark_wraith"),
        "axe_axe_counter_helix" => Some("axe_counter_helix"),
        "axe_battle_hunger" => Some("axe_battle_hunger"),
        "bex_bex_cosmic_horrors" => Some("bex_cosmic_horrors"),
        "bex_bex_shriek_damage" => Some("bex_shriek"),
        "bex_bex_tendril_damage" => Some("bex_cosmic_horrors"),
        "crystal_maiden_crystal_maiden_frostbite" => Some("crystal_maiden_frostbite"),
        "dark_seer_dark_seer_ion" => Some("dark_seer_ion_shell"),
        "dark_seer_vacuum" => Some("dark_seer_vacuum"),
        "dawnbreaker_phys_luminosity" => Some("dawnbreaker_luminosity"),
        "dazzle_magic_poison" => Some("dazzle_shadow_wave"),
        "gyrocopter_magic_missile" => Some("gyrocopter_homing_missile"),
        "gyrocopter_phys_flak" => Some("gyrocopter_flak_cannon"),
        "hoodwink_phys_acorn" => Some("hoodwink_acorn_shot"),
        "keeper_of_the_light_keeper_of_the_2" => Some("keeper_of_the_light_illuminate"),
        "keeper_of_the_light_keeper_of_the_3" => Some("keeper_of_the_light_chakra_magic"),
        "kunkka_phys_tidebringer" => Some("kunkka_tidebringer"),
        "legion_commander_legion_commander_moment" => Some("legion_commander_moment_of_courage"),
        "lina_magic_fiery" | "lina_phys_fiery" => Some("lina_fiery_soul"),
        "marci_bodyguard" => Some("marci_bodyguard"),
        "mars_mars_gods_rebuke" => Some("mars_gods_rebuke"),
        "mirana_magic_starfall" => Some("mirana_starfall"),
        "mirana_phys_leap" => Some("mirana_leap"),
        "muerta_muerta_gunslinger_double" => Some("muerta_gunslinger"),
        "muerta_muerta_the_calling" => Some("muerta_the_calling"),
        "oracle_oracle_purifying_flames" => Some("oracle_purifying_flames"),
        "shredder_shredder_whirling_death" => Some("shredder_whirling_death"),
        "snapfire_phys_shredder" => Some("snapfire_lil_shredder"),
        "sniper_sniper_headshot_damage" => Some("sniper_headshot"),
        "spirit_breaker_spirit_breaker_bulldoze" => Some("spirit_breaker_bulldoze"),
        "spirit_breaker_spirit_breaker_charge" => Some("spirit_breaker_charge_of_darkness"),
        "techies_techies_reactive_tazer" => Some("techies_reactive_tazer"),
        "techies_techies_sticky_bomb" => Some("techies_sticky_bomb"),
        "troll_warlord_troll_warlord_fervor" => Some("troll_warlord_fervor"),
        "troll_warlord_troll_warlord_fervor_3" => Some("troll_warlord_berserkers_rage"),
        "ursa_ursa_earthshock_AbilityDamage" => Some("ursa_earthshock"),
        "ursa_ursa_fury_swipes" => Some("ursa_fury_swipes"),
        "venomancer_snakekiss" => Some("venomancer_snakekiss"),
        "venomancer_venomancer_plague_ward_3" => Some("venomancer_plague_ward"),
        "venomancer_venomous_gale" => Some("venomancer_venomous_gale"),
        "void_spirit_void_spirit_aether" => Some("void_spirit_aether_remnant"),
        "void_spirit_void_spirit_resonant" => Some("void_spirit_resonant_pulse"),
        "windrunner_windrunner_powershot_dc" => Some("windrunner_powershot"),
        "windrunner_windrunner_tailwind_dc" => Some("windrunner_windrun"),
        _ => None,
    }
}

/// Validate that a 10-level skill order strictly obeys Dota 2 skill-learning rules:
/// - Basic skills (Q/W/E): at `hero_level = idx + 1`, cumulative points `<= (hero_level + 1) / 2` and `<= 4`.
/// - Ultimate (R): learned at most once in Lv1..=10, and only at `hero_level >= 6`.
pub fn is_legal_10lvl_skill_order(hero_npc: &str, order: &[String]) -> bool {
    if hero_npc == "npc_dota_hero_invoker" {
        return true;
    }
    let Some(slots) = crate::core::midway::hero_qwer_slots(hero_npc) else {
        return true;
    };
    if order.len() != 10 {
        return false;
    }
    let mut ranks = [0usize; 4];
    for (idx, raw) in order.iter().enumerate() {
        let lvl = idx + 1;
        let bare = bare_skill_slug(raw);
        let Some(si) = slots
            .iter()
            .position(|&s| !s.is_empty() && (bare == s || raw == s))
        else {
            return false;
        };
        if si == 3 {
            if lvl < 6 || ranks[3] >= 1 {
                return false;
            }
        } else {
            let next_rank = ranks[si] + 1;
            if next_rank > 4 || next_rank > lvl.div_ceil(2) {
                return false;
            }
        }
        ranks[si] += 1;
    }
    true
}

/// Reconstruct a strictly legal 10-level Dota 2 skill order with `lv1_opener` at Lv1,
/// `prio[0]` maxed at Lv7, `prio[1]` maxed by Lv9..=10, `prio[2]` at 1 point, and `ult` at Lv6.
fn reconstruct_legal_10lvl_order(
    lv1_opener: usize,
    prio: [usize; 3],
    has_ult: bool,
    slot_names: &[String; 4],
) -> Vec<String> {
    let mut ranks = [0usize; 4];
    let mut seq = Vec::with_capacity(10);
    for lvl in 1usize..=10 {
        let chosen = if lvl == 6 && has_ult && ranks[3] == 0 {
            3
        } else if lvl == 1 {
            lv1_opener
        } else {
            prio.iter()
                .copied()
                .find(|&s| ranks[s] < 4 && ranks[s] < lvl.div_ceil(2))
                .unwrap_or(prio[0])
        };
        ranks[chosen] += 1;
        seq.push(slot_names[chosen].clone());
    }
    seq
}

/// Deterministic 3-axiom normalizer for Midway 10-level `skill_order` sequences (skips Invoker):
/// 1. Axiom 1: Signature basic skill (Table C) is maxed first by Lv7 (with Spirit Breaker Charge
///    locking Greater Bash as #2 secondary).
/// 2. Axiom 2: Lv1 (`skill_order[0]`) is NEVER a Table A zero-waveclear/utility skill or Ultimate R.
/// 3. Axiom 3: Regular archetypes whose signature basic skill is an active opener (not in Table A/B)
///    start with that signature skill at Lv1.
///
/// Preserves the exact skill string IDs originally present in `skill_order`.
pub fn normalize_midway_skill_order(
    hero_npc: &str,
    arch_id: Option<&str>,
    skill_order: &mut Vec<String>,
) {
    if hero_npc == "npc_dota_hero_invoker" || skill_order.is_empty() {
        return;
    }
    let Some(slots) = crate::core::midway::hero_qwer_slots(hero_npc) else {
        return;
    };
    let has_ult = !slots[3].is_empty();
    let slot_of = |raw: &str| -> Option<usize> {
        let bare = bare_skill_slug(raw);
        slots
            .iter()
            .position(|&s| !s.is_empty() && (bare == s || raw == s))
    };

    // Preserve exact string IDs originally used in this hero's `skill_order`.
    let mut slot_names: [String; 4] = std::array::from_fn(|i| slots[i].to_string());
    let mut seen_slot = [false; 4];
    for raw in skill_order.iter() {
        if let Some(si) = slot_of(raw) {
            if !seen_slot[si] {
                slot_names[si] = raw.clone();
                seen_slot[si] = true;
            }
        }
    }

    // Derive current basic-skill priority `[prio0, prio1, prio2]` and Lv7 maxing index.
    let mut counts = [0usize; 3];
    let mut max_lvl = [usize::MAX; 3];
    let mut first_pos = [usize::MAX; 3];
    for (idx, raw) in skill_order.iter().enumerate() {
        if let Some(si) = slot_of(raw) {
            if si < 3 {
                counts[si] += 1;
                if first_pos[si] == usize::MAX {
                    first_pos[si] = idx;
                }
                if counts[si] == 4 && max_lvl[si] == usize::MAX {
                    max_lvl[si] = idx;
                }
            }
        }
    }
    let mut prio = [0usize, 1, 2];
    prio.sort_by(|&a, &b| {
        counts[b]
            .cmp(&counts[a])
            .then_with(|| max_lvl[a].cmp(&max_lvl[b]))
            .then_with(|| first_pos[a].cmp(&first_pos[b]))
            .then_with(|| a.cmp(&b))
    });

    let mut lv1_slot = skill_order
        .first()
        .and_then(|s| slot_of(s))
        .unwrap_or(prio[0]);
    let mut changed = !is_legal_10lvl_skill_order(hero_npc, skill_order);

    let sig_slot = arch_id
        .and_then(explicit_arch_signature_basic_skill)
        .and_then(slot_of)
        .filter(|&s| s < 3);

    // Axiom 1: Signature basic skill must be the Lv7 primary maxed skill.
    if let Some(sig) = sig_slot {
        if arch_id == Some("spirit_breaker_spirit_breaker_charge") {
            if let Some(bash) = slot_of("spirit_breaker_greater_bash") {
                let third = (0..3).find(|&s| s != sig && s != bash).unwrap_or(1);
                if prio[0] != sig || prio[1] != bash || max_lvl[sig] > 6 {
                    prio = [sig, bash, third];
                    changed = true;
                }
            }
        } else if prio[0] != sig || max_lvl[sig] > 6 {
            let mut rest = prio.into_iter().filter(|&s| s != sig);
            let p1 = rest.next().unwrap_or(0);
            let p2 = rest.next().unwrap_or(1);
            prio = [sig, p1, p2];
            changed = true;
        }
    }

    // Axiom 2: Lv1 opener must never be a Table A forbidden skill or Ultimate R.
    if lv1_slot >= 3 || is_lv1_forbidden_skill(slots[lv1_slot]) {
        let is_good_active =
            |s: usize| !is_lv1_forbidden_skill(slots[s]) && !is_lv1_non_priority_passive(slots[s]);
        let chosen = if is_good_active(prio[0]) {
            prio[0]
        } else if is_good_active(prio[1]) {
            prio[1]
        } else {
            let mom_pick = crate::core::midway::mom_engine::embedded_mom_data_zh()
                .skills
                .get(hero_npc)
                .and_then(|v| v.get("o"))
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter().filter_map(|x| x.as_str()).find_map(|raw| {
                        let s = slot_of(raw)?;
                        (s < 3 && is_good_active(s)).then_some(s)
                    })
                });
            mom_pick
                .or_else(|| {
                    prio.iter()
                        .copied()
                        .find(|&s| !is_lv1_forbidden_skill(slots[s]))
                })
                .unwrap_or(0)
        };
        lv1_slot = chosen;
        changed = true;
    }

    // Axiom 3: Active signature basic skill (not in Table A/B) aligns to Lv1.
    if let Some(sig) = sig_slot {
        if !is_lv1_forbidden_skill(slots[sig])
            && !is_lv1_non_priority_passive(slots[sig])
            && lv1_slot != sig
        {
            lv1_slot = sig;
            changed = true;
        }
    }

    if changed {
        *skill_order = reconstruct_legal_10lvl_order(lv1_slot, prio, has_ult, &slot_names);
    }
}

impl MidwayDb {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let raw: MidwayData =
            serde_json::from_slice(bytes).map_err(|e| format!("Invalid midway_data.json: {e}"))?;
        Ok(Self::from_data(raw))
    }

    pub fn from_data(mut raw: MidwayData) -> Self {
        for hero in &mut raw.heroes {
            for arch in &mut hero.build_archetypes {
                normalize_midway_skill_order(&hero.npc, Some(&arch.id), &mut arch.skill_order);
            }
            if let Some(ag) = &mut hero.aghanim_archetype {
                normalize_midway_skill_order(&hero.npc, None, &mut ag.skill_order);
            }
        }
        for neutral in &mut raw.neutral_archetypes {
            for (hero_npc, ov) in &mut neutral.by_hero {
                normalize_midway_skill_order(hero_npc, None, &mut ov.skill_order);
            }
        }

        let mut hero_by_npc = HashMap::with_capacity(raw.heroes.len());
        let mut hero_by_short = HashMap::with_capacity(raw.heroes.len());
        for (i, h) in raw.heroes.iter().enumerate() {
            hero_by_npc.insert(h.npc.to_ascii_lowercase(), i);
            hero_by_short.insert(h.short.to_ascii_lowercase(), i);
        }

        let mut item_by_id = HashMap::with_capacity(raw.items.len() * 2);
        let mut item_by_icon = HashMap::with_capacity(raw.items.len());
        for (i, it) in raw.items.iter().enumerate() {
            item_by_id.insert(it.id.clone(), i);
            item_by_icon.insert(it.icon_id, i);
        }
        // Automatically register non-`dc_` Valve GSI aliases (`item_<slug>` -> `item_dc_<slug>`)
        // without overwriting any canonical item ID.
        for (i, it) in raw.items.iter().enumerate() {
            if let Some(slug) = it.id.strip_prefix("item_dc_") {
                item_by_id.entry(format!("item_{slug}")).or_insert(i);
            }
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
        self.item_by_id
            .get(id)
            .and_then(|&i| self.raw.items.get(i))
    }

    /// Canonicalize a raw Valve GSI item ID to its canonical `MidwayItem.id`.
    /// Resolves non-`dc_` aliases (`item_<slug>` -> `item_dc_<slug>`) and strips
    /// attribute-toggle suffixes (`_str` / `_agi` / `_int`) when the base item exists.
    pub fn canonical_item_id<'a>(&'a self, raw: &'a str) -> &'a str {
        if let Some(it) = self.item(raw) {
            return it.id.as_str();
        }
        for suffix in ["_str", "_agi", "_int"] {
            if let Some(stripped) = raw.strip_suffix(suffix) {
                if let Some(it) = self.item(stripped) {
                    return it.id.as_str();
                }
            }
        }
        raw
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

    /// Resolve official circular ability / item-affix / souvenir icon ID from `aug_icon_index`.
    pub fn aug_icon_id(&self, affix_id: &str, target: &str) -> Option<u16> {
        let idx = &self.raw.aug_icon_index;
        if let Some(&id) = idx.get(affix_id) {
            return Some(id);
        }
        if !target.is_empty() {
            if let Some(&id) = idx.get(target) {
                return Some(id);
            }
            if let Some(stripped) = target.strip_suffix("_dc") {
                if let Some(&id) = idx.get(stripped) {
                    return Some(id);
                }
            } else {
                let with_dc = format!("{target}_dc");
                if let Some(&id) = idx.get(&with_dc) {
                    return Some(id);
                }
            }
            let relic_key = format!("item_dark_carnival_relic_{target}");
            if let Some(&id) = idx.get(&relic_key) {
                return Some(id);
            }
        }
        if is_eldritch_curse_affix_id(affix_id) {
            if let Some(&id) = idx.get("eldritch") {
                return Some(id);
            }
        }
        None
    }

    /// True if the given souvenir has at least one official `pool == "Souvenir"` augment
    /// (excludes `monkeys_paw` and `riftshadow_crystal` which have 0 souvenir augments).
    pub fn souvenir_has_augments(&self, souv_id_or_short: &str) -> bool {
        let Some(sv) = self.souvenir(souv_id_or_short) else {
            return false;
        };
        self.raw
            .affixes
            .iter()
            .any(|af| af.pool == "Souvenir" && (af.target == sv.id || af.target == sv.short))
    }

    /// Return all official `pool == "Souvenir"` exclusive affixes belonging to the given souvenir.
    pub fn souvenir_affixes(&self, souv_id_or_short: &str) -> Vec<&MidwayAffix> {
        let Some(sv) = self.souvenir(souv_id_or_short) else {
            return Vec::new();
        };
        self.raw
            .affixes
            .iter()
            .filter(|af| af.pool == "Souvenir" && (af.target == sv.id || af.target == sv.short))
            .collect()
    }

    /// Dynamic expected value of rolling a souvenir augment given the player's currently owned souvenirs.
    /// Returns `Some((mean_delta, max_delta, count))` across all `pool == "Souvenir"` affixes belonging to
    /// `owned_souvenirs`, or `None` when the player owns 0 augmentable souvenirs (e.g. empty or only
    /// `monkeys_paw` / `riftshadow_crystal`).
    pub fn owned_souvenir_augment_ev(
        &self,
        hero_npc: &str,
        arch_id: &str,
        owned_souvenirs: &[String],
    ) -> Option<(f32, f32, usize)> {
        if owned_souvenirs.is_empty() {
            return None;
        }
        let owned_ids: std::collections::HashSet<&str> = owned_souvenirs
            .iter()
            .filter_map(|s| self.souvenir(s).map(|sv| sv.id.as_str()))
            .collect();
        if owned_ids.is_empty() {
            return None;
        }
        let mut sum = 0.0f32;
        let mut max_d = f32::NEG_INFINITY;
        let mut cnt = 0usize;
        for af in &self.raw.affixes {
            if af.pool != "Souvenir" {
                continue;
            }
            if !owned_ids.contains(af.target.as_str()) {
                continue;
            }
            let arch_u = self.arch_aug_utility(hero_npc, arch_id, &af.short);
            let d = if arch_u.abs() > 0.001 {
                arch_u
            } else {
                af.global_delta
            };
            sum += d;
            if d > max_d {
                max_d = d;
            }
            cnt += 1;
        }
        if cnt == 0 {
            None
        } else {
            Some((sum / cnt as f32, max_d, cnt))
        }
    }

    /// Unified souvenir-augment EV score (`mean_ev * 0.65 + max_ev * 0.35`) shared by Shop Step 3C
    /// and Crumpy / DoorPrize visitor evaluation.
    pub fn owned_souvenir_augment_pts(
        &self,
        hero_npc: &str,
        arch_id: &str,
        owned_souvenirs: &[String],
    ) -> Option<f32> {
        let (mean_ev, max_ev, _) =
            self.owned_souvenir_augment_ev(hero_npc, arch_id, owned_souvenirs)?;
        Some(mean_ev * 0.65 + max_ev * 0.35)
    }

    /// Resolve official souvenir icon ID from `aug_icon_index`.
    pub fn souvenir_icon_id(&self, id_or_short: &str) -> Option<u16> {
        let idx = &self.raw.aug_icon_index;
        if let Some(&id) = idx.get(id_or_short) {
            return Some(id);
        }
        let relic_key = format!("item_dark_carnival_relic_{id_or_short}");
        idx.get(&relic_key).copied()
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
        let canon = self.canonical_item_id(item_id);
        self.raw
            .team_auras
            .iter()
            .find(|g| g.ids.iter().any(|x| x == item_id || x == canon))
    }

    /// Total high-difficulty cleared player records `P_clear = sum C(h)` (`.max(1)` guarded).
    pub fn total_hero_clears(&self) -> u32 {
        self.raw
            .heroes
            .iter()
            .map(|h| h.clear_count)
            .sum::<u32>()
            .max(1)
    }

    /// Orthogonal Mantel-Haenszel + `win_model` EB teammate synergy residual (percentage points)
    /// between candidate `hero_npc` and picked ally `ally_npc`.
    pub fn hero_pair_delta(&self, hero_npc: &str, ally_npc: &str) -> f32 {
        let (a, b) = if hero_npc < ally_npc {
            (hero_npc, ally_npc)
        } else {
            (ally_npc, hero_npc)
        };
        let key = format!("{a}|{b}");
        let v = self
            .raw
            .team_pairs
            .get(&key)
            .map(|x| x.1)
            .unwrap_or(0.0);
        if v.is_finite() {
            v.clamp(-6.0, 6.0)
        } else {
            0.0
        }
    }

    /// Cleared-run co-occurrence lift between candidate `hero_npc` and picked ally `ally_npc`:
    /// `co_lift(h, a) = (C(h, a) + 20 * p0) / (C(a) * p0 + 20)` where `p0 = 3 * C(h) / (P_clear - C(a))`.
    pub fn hero_co_lift(&self, hero_npc: &str, ally_npc: &str) -> f32 {
        let p_clear = self.total_hero_clears() as f32;
        let ch = self.hero(hero_npc).map(|h| h.clear_count as f32).unwrap_or(0.0);
        let ca = self.hero(ally_npc).map(|h| h.clear_count as f32).unwrap_or(0.0);
        if ch <= 0.0 || ca <= 0.0 {
            return 1.0;
        }
        let denom_p0 = (p_clear - ca).max(1.0);
        let p0 = (3.0 * ch / denom_p0).clamp(0.0, 1.0);
        let (a, b) = if hero_npc < ally_npc {
            (hero_npc, ally_npc)
        } else {
            (ally_npc, hero_npc)
        };
        let key = format!("{a}|{b}");
        let c_ha = self
            .raw
            .team_pairs
            .get(&key)
            .map(|x| x.0.max(0.0))
            .unwrap_or(0.0);
        let lift = (c_ha + 20.0 * p0) / (ca * p0 + 20.0).max(1.0);
        if lift.is_finite() {
            lift.max(0.01)
        } else {
            1.0
        }
    }

    /// Fallback hero-level cleared-run item share & count (`(clear_share_pct, clear_count)`).
    pub fn hero_item_clear_share(&self, hero_npc: &str, item_id: &str) -> Option<(f32, u32)> {
        let (share, count) = self
            .hero(hero_npc)
            .and_then(|hero| hero.item_stats.get(item_id).copied())?;
        let n = count.round().max(0.0) as u32;
        if n > 0 && share.is_finite() {
            Some((share.clamp(0.0, 100.0), n))
        } else {
            None
        }
    }

    /// Bounded monotone projection from cleared-run souvenir share `S_souv in [0, 100]`
    /// to shop/reward utility `U_souv in [-2.0, 6.0]` (`0.0` when absent).
    #[inline]
    pub fn project_souv_utility(clear_share_pct: Option<f32>) -> f32 {
        match clear_share_pct {
            Some(s) if s.is_finite() => ((s - 12.0) * 0.20).clamp(-2.0, 6.0),
            _ => 0.0,
        }
    }

    /// Bounded monotone projection from cleared-run augment share `S_aug in [0, 100]`
    /// to shop/placement utility `U_aug in [-3.0, 7.0]` (`0.0` when absent).
    #[inline]
    pub fn project_aug_utility(clear_share_pct: Option<f32>) -> f32 {
        match clear_share_pct {
            Some(s) if s.is_finite() => ((s - 15.0) * 0.14).clamp(-3.0, 7.0),
            _ => 0.0,
        }
    }

    pub fn souv_utility(&self, hero_npc: &str, souv_short: &str) -> f32 {
        let short = souv_short
            .trim()
            .trim_start_matches("item_dark_carnival_relic_");
        let share = self
            .hero(hero_npc)
            .and_then(|hero| hero.souv_stats.get(short).copied())
            .filter(|&(_, n)| n > 0.0)
            .map(|(s, _)| s);
        Self::project_souv_utility(share)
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

    pub fn neutral_hero_override(
        &self,
        arch_id: &str,
        hero_npc: &str,
    ) -> Option<&HeroNeutralOverride> {
        if hero_npc.is_empty() {
            return None;
        }
        self.neutral_archetype(arch_id)
            .and_then(|n| n.by_hero.get(hero_npc))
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

    pub fn neutral_hero_clear_share(&self, neutral: &NeutralBuildArchetype, hero_npc: &str) -> f32 {
        neutral
            .hero_clear_shares
            .get(hero_npc)
            .copied()
            .unwrap_or(neutral.clear_share)
    }

    pub fn neutral_hero_clear_count(&self, neutral: &NeutralBuildArchetype, hero_npc: &str) -> u32 {
        neutral
            .hero_clear_counts
            .get(hero_npc)
            .copied()
            .unwrap_or(0)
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

    /// Effective role archetype for `item_stat_bonus` host valuation:
    /// When a build archetype is tagged `Frontline` (e.g. `oracle_oracle_purifying_flames`),
    /// if the hero's base role is `"heal"` or `"support"` and the archetype's primary kit contains
    /// at least 2 magic cooldown/mana core items, value panel stats and cooldown reduction as `Magic`.
    pub fn effective_stat_bonus_role(&self, hero_npc: &str, arch_id: &str) -> Archetype {
        let role = self.archetype_role(hero_npc, arch_id);
        if role != Archetype::Frontline {
            return role;
        }
        let is_heal_or_support = self
            .hero(hero_npc)
            .is_some_and(|h| h.role == "heal" || h.role == "support");
        if !is_heal_or_support {
            return role;
        }
        const MAGIC_CASTER_CORE_ITEMS: &[&str] = &[
            "item_octarine_core",
            "item_dc_spell_prism",
            "item_wind_waker",
            "item_aether_lens",
            "item_kaya",
            "item_arcane_blink",
            "item_refresher",
            "item_kaya_and_sange",
            "item_yasha_and_kaya",
            "item_ethereal_blade",
            "item_sheepstick",
            "item_cyclone",
            "item_spirit_vessel",
            "item_shivas_guard",
        ];
        let magic_core_count = self
            .build_archetype(hero_npc, arch_id)
            .and_then(|a| a.kits.first())
            .map(|kit| {
                kit.items
                    .iter()
                    .filter(|id| MAGIC_CASTER_CORE_ITEMS.contains(&id.as_str()))
                    .count()
            })
            .unwrap_or(0);
        if magic_core_count >= 2 {
            Archetype::Magic
        } else {
            role
        }
    }

    /// Global item sample count across cleared/all runs (from `global_items` table).
    pub fn global_item_count(&self, item_id: &str) -> u32 {
        let canonical = self.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        self.raw
            .global_items
            .get(canonical)
            .map(|&(_, n)| n.round().max(0.0) as u32)
            .unwrap_or(0)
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

    /// Archetype-conditioned full item stat (supports both hero & `neutral:<short>` archetypes,
    /// prioritizing hero-specialized `by_hero` overrides for neutral archetypes).
    pub fn arch_item_stat(&self, hero_npc: &str, arch_id: &str, item_id: &str) -> Option<&ArchItemStat> {
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if !ov.item_stats.is_empty() {
                    return ov.item_stats.get(item_id);
                }
            }
            return self
                .neutral_archetype(arch_id)
                .and_then(|n| n.item_stats.get(item_id));
        }
        self.build_archetype(hero_npc, arch_id)
            .and_then(|a| a.item_stats.get(item_id))
    }

    /// Archetype-conditioned cleared-run item share (`(clear_share_pct, clear_count)`).
    /// Returns `None` when `sample_n == 0`.
    pub fn arch_item_clear_share(
        &self,
        hero_npc: &str,
        arch_id: &str,
        item_id: &str,
    ) -> Option<(f32, u32)> {
        if let Some(st) = self.arch_item_stat(hero_npc, arch_id, item_id) {
            if st.sample_n > 0 && st.pick_rate.is_finite() {
                return Some(((st.pick_rate * 100.0).clamp(0.0, 100.0), st.sample_n));
            }
            return None;
        }
        None
    }

    /// Archetype-conditioned cleared-run augment share `S_aug in [0.0, 100.0]`.
    pub fn arch_aug_clear_share(
        &self,
        hero_npc: &str,
        arch_id: &str,
        affix_short: &str,
    ) -> Option<f32> {
        let short = affix_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if !ov.aug_stats.is_empty() {
                    return ov.aug_stats.get(short).copied().filter(|v| v.is_finite());
                }
            }
            if let Some(n) = self.neutral_archetype(arch_id) {
                return n.aug_stats.get(short).copied().filter(|v| v.is_finite());
            }
        }
        if let Some(arch) = self.build_archetype(hero_npc, arch_id) {
            if let Some(&v) = arch.aug_stats.get(short) {
                if v.is_finite() {
                    return Some(v.clamp(0.0, 100.0));
                }
            }
            if !arch.aug_stats.is_empty() {
                return None;
            }
        }
        self.hero(hero_npc)
            .and_then(|hero| hero.aug_stats.get(short).copied())
            .filter(|&(s, n)| n > 0.0 && s.is_finite())
            .map(|(s, _)| s.clamp(0.0, 100.0))
    }

    fn is_foreign_hero_affix(&self, hero_npc: &str, short: &str) -> bool {
        !hero_npc.is_empty()
            && self
                .affix(short)
                .is_some_and(|af| !af.hero.is_empty() && af.hero != hero_npc)
    }

    fn map_aug_median_baseline(&self, m: &BTreeMap<String, f32>) -> f32 {
        let mut vals: Vec<f32> = m.values().copied().filter(|v| v.is_finite()).collect();
        if vals.len() < 5 {
            vals = self
                .raw
                .affixes
                .iter()
                .filter(|a| {
                    !matches!(a.pool.as_str(), "Eldritch" | "EventNPC")
                        && a.global_delta.is_finite()
                        && a.global_delta.abs() > 1e-4
                })
                .map(|a| a.global_delta)
                .collect();
        }
        if vals.is_empty() {
            return 0.0;
        }
        vals.sort_by(|a, b| a.total_cmp(b));
        let mid = vals.len() / 2;
        if vals.len() % 2 == 1 {
            vals[mid]
        } else {
            0.5 * (vals[mid - 1] + vals[mid])
        }
    }

    /// Mean absolute empirical win-rate penalty (`|global_delta|` in pp) across all baked
    /// Eldritch curse affixes. Shared single source of truth across buy-time drag and cleanse EV.
    pub fn mean_eldritch_abs_delta(&self) -> f32 {
        let (sum, cnt) = self
            .raw
            .affixes
            .iter()
            .filter(|a| a.pool == "Eldritch" && a.global_delta.abs() > 0.0)
            .fold((0.0f32, 0usize), |(s, c), a| (s + a.global_delta.abs(), c + 1));
        if cnt > 0 {
            sum / cnt as f32
        } else {
            0.8
        }
    }

    /// Archetype-conditioned equal-wealth (`diff x net_worth`) Mantel-Haenszel + Hierarchical EB
    /// causal augment win-rate lift in percentage points (`eb_lift_arch`, prior `eb_lift_hero`, `k = 25.0`).
    pub fn arch_aug_win_delta(
        &self,
        hero_npc: &str,
        arch_id: &str,
        affix_short: &str,
    ) -> Option<f32> {
        let short = affix_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        if self.is_foreign_hero_affix(hero_npc, short) {
            return None;
        }
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if let Some(&v) = ov.aug_win_deltas.get(short) {
                    if v.is_finite() {
                        return Some(v);
                    }
                }
            }
            if let Some(n) = self.neutral_archetype(arch_id) {
                if let Some(&v) = n.aug_win_deltas.get(short) {
                    if v.is_finite() {
                        return Some(v);
                    }
                }
            }
            return None;
        }
        if let Some(arch) = self.build_archetype(hero_npc, arch_id) {
            if let Some(&v) = arch.aug_win_deltas.get(short) {
                if v.is_finite() {
                    return Some(v);
                }
            }
        }
        None
    }

    /// Empirical median baseline of `aug_win_deltas` for `(hero_npc, arch_id)`, clamped to
    /// `[0.0, 2.0]`, removing the uncentered survivorship drift caused by cleared runs holding
    /// more total augments at equal net worth.
    pub fn arch_aug_baseline(&self, hero_npc: &str, arch_id: &str) -> f32 {
        let map_opt: Option<&BTreeMap<String, f32>> = if arch_id.starts_with("neutral:") {
            self.neutral_hero_override(arch_id, hero_npc)
                .filter(|ov| !ov.aug_win_deltas.is_empty())
                .map(|ov| &ov.aug_win_deltas)
                .or_else(|| {
                    self.neutral_archetype(arch_id)
                        .filter(|n| !n.aug_win_deltas.is_empty())
                        .map(|n| &n.aug_win_deltas)
                })
        } else {
            self.build_archetype(hero_npc, arch_id)
                .filter(|a| !a.aug_win_deltas.is_empty())
                .map(|a| &a.aug_win_deltas)
                .or_else(|| {
                    self.hero(hero_npc)
                        .and_then(|h| h.aghanim_archetype.as_ref())
                        .filter(|ag| ag.id == arch_id && !ag.aug_win_deltas.is_empty())
                        .map(|ag| &ag.aug_win_deltas)
                })
        };

        if let Some(m) = map_opt {
            self.map_aug_median_baseline(m)
        } else {
            let empty = BTreeMap::new();
            self.map_aug_median_baseline(&empty)
        }
    }

    /// Archetype-conditioned augment win-point utility (percentage points of equal-wealth WR lift).
    /// Prefers real baked Hierarchical-EB `arch_aug_win_delta` when available; falls back to
    /// cleared-run share projection `U_aug = ((S_aug - 15.0) * 0.14).clamp(-3.0, 7.0)` for synthetic
    /// test fixtures or unobserved affixes.
    pub fn arch_aug_utility(&self, hero_npc: &str, arch_id: &str, affix_short: &str) -> f32 {
        let short = affix_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        if self.is_foreign_hero_affix(hero_npc, short) {
            return 0.0;
        }
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if let Some(&v) = ov.aug_win_deltas.get(short) {
                    if v.is_finite() {
                        return v;
                    }
                }
            }
            if let Some(n) = self.neutral_archetype(arch_id) {
                if let Some(&v) = n.aug_win_deltas.get(short) {
                    if v.is_finite() {
                        let shrunk = v * 0.65;
                        if let Some(wm) = crate::core::midway::win_model_aug_eb(hero_npc, short) {
                            if wm <= 0.2 {
                                return wm.min(shrunk);
                            }
                        }
                        return shrunk;
                    }
                }
            }
            return Self::project_aug_utility(self.arch_aug_clear_share(hero_npc, arch_id, short));
        }
        if let Some(delta_pp) = self.arch_aug_win_delta(hero_npc, arch_id, short) {
            return delta_pp;
        }
        Self::project_aug_utility(self.arch_aug_clear_share(hero_npc, arch_id, short))
    }

    /// Baseline-centered excess augment win-rate lift (`raw_delta - arch_aug_baseline`) in
    /// percentage points. Removes the `+1.2..+1.6pp` total-augment-count drift baked into raw
    /// `(diff x nw)` Mantel-Haenszel deltas so only genuinely above-baseline affixes carry
    /// positive excess EV.
    pub fn arch_aug_excess_utility(&self, hero_npc: &str, arch_id: &str, affix_short: &str) -> f32 {
        let short = affix_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        if self.is_foreign_hero_affix(hero_npc, short) {
            return 0.0;
        }
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if let Some(&v) = ov.aug_win_deltas.get(short) {
                    if v.is_finite() {
                        let baseline = self.map_aug_median_baseline(&ov.aug_win_deltas);
                        return v - baseline;
                    }
                }
            }
            if let Some(n) = self.neutral_archetype(arch_id) {
                if let Some(&v) = n.aug_win_deltas.get(short) {
                    if v.is_finite() {
                        let global_baseline = self.map_aug_median_baseline(&n.aug_win_deltas);
                        let global_excess = v - global_baseline;
                        let shrunk = global_excess * 0.65;
                        if let Some(wm) = crate::core::midway::win_model_aug_eb(hero_npc, short) {
                            if wm <= 0.2 {
                                return wm.min(shrunk);
                            }
                        }
                        return shrunk;
                    }
                }
            }
            return Self::project_aug_utility(self.arch_aug_clear_share(hero_npc, arch_id, short));
        }
        if let Some(delta_pp) = self.arch_aug_win_delta(hero_npc, arch_id, short) {
            return delta_pp - self.arch_aug_baseline(hero_npc, arch_id);
        }
        Self::project_aug_utility(self.arch_aug_clear_share(hero_npc, arch_id, short))
    }

    /// Clear-share-weighted expected excess WR lift (percentage points) of a future positive
    /// core/universal augment socketed into an open slot for `(hero_npc, arch_id)`.
    /// Used by `support_all` / `support_adjacent` to value future fillable empty sockets.
    pub fn arch_expected_core_excess_lift(&self, hero_npc: &str, arch_id: &str) -> f32 {
        let mut w_sum = 0.0f32;
        let mut v_sum = 0.0f32;
        for af in &self.raw.affixes {
            if matches!(af.pool.as_str(), "Eldritch" | "EventNPC" | "Souvenir") {
                continue;
            }
            if matches!(af.short.as_str(), "support_all" | "support_adjacent") {
                continue;
            }
            if !af.hero.is_empty() && !hero_npc.is_empty() && af.hero != hero_npc {
                continue;
            }
            let excess = self.arch_aug_excess_utility(hero_npc, arch_id, &af.short);
            if excess <= 0.3 {
                continue;
            }
            let share = self
                .arch_aug_clear_share(hero_npc, arch_id, &af.short)
                .unwrap_or(5.0)
                .max(1.0);
            w_sum += share;
            v_sum += share * excess;
        }
        if w_sum > 0.0 {
            (v_sum / w_sum).clamp(0.6, 3.5)
        } else {
            1.5
        }
    }

    /// Archetype-conditioned cleared-run souvenir share `S_souv in [0.0, 100.0]`.
    pub fn arch_souv_clear_share(
        &self,
        hero_npc: &str,
        arch_id: &str,
        souv_short: &str,
    ) -> Option<f32> {
        let short = souv_short
            .trim()
            .trim_start_matches("item_dark_carnival_relic_");
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if !ov.souv_stats.is_empty() {
                    return ov.souv_stats.get(short).copied().filter(|v| v.is_finite());
                }
            }
            if let Some(n) = self.neutral_archetype(arch_id) {
                return n.souv_stats.get(short).copied().filter(|v| v.is_finite());
            }
        }
        if let Some(arch) = self.build_archetype(hero_npc, arch_id) {
            if let Some(&v) = arch.souv_stats.get(short) {
                if v.is_finite() {
                    return Some(v.clamp(0.0, 100.0));
                }
            }
            if !arch.souv_stats.is_empty() {
                return None;
            }
        }
        self.hero(hero_npc)
            .and_then(|hero| hero.souv_stats.get(short).copied())
            .filter(|&(s, n)| n > 0.0 && s.is_finite())
            .map(|(s, _)| s.clamp(0.0, 100.0))
    }

    /// Archetype-conditioned bounded souvenir utility `U_souv = ((S_souv - 12.0) * 0.20).clamp(-2.0, 6.0)`
    /// (`0.0` when absent from table).
    pub fn arch_souv_utility(&self, hero_npc: &str, arch_id: &str, souv_short: &str) -> f32 {
        Self::project_souv_utility(self.arch_souv_clear_share(hero_npc, arch_id, souv_short))
    }

    /// Archetype-conditioned top skill order (first 10 non-attribute abilities).
    pub fn arch_skill_order(&self, hero_npc: &str, arch_id: &str) -> Option<&[String]> {
        if arch_id.starts_with("neutral:") {
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if !ov.skill_order.is_empty() {
                    return Some(&ov.skill_order);
                }
            }
            let arch = self.default_build_archetype(hero_npc)?;
            return if arch.skill_order.is_empty() {
                None
            } else {
                Some(&arch.skill_order)
            };
        }
        let arch = self.build_archetype(hero_npc, arch_id)?;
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
            if let Some(ov) = self.neutral_hero_override(arch_id, hero_npc) {
                if !ov.kits.is_empty() {
                    return ov.kits.as_slice();
                }
            }
            return self
                .neutral_archetype(arch_id)
                .map(|n| n.kits.as_slice())
                .unwrap_or(&[]);
        }
        self.build_archetype(hero_npc, arch_id)
            .map(|a| a.kits.as_slice())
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
            if let Some(t) = self
                .neutral_hero_override(arch_id, hero_npc)
                .and_then(|ov| ov.item_timings.get(item_id))
            {
                return Some(t);
            }
            if let Some(t) = self
                .default_build_archetype(hero_npc)
                .and_then(|a| a.item_timings.get(item_id))
            {
                return Some(t);
            }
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

    /// Smooth continuous early-buy opportunity-cost discount `∈ [0.35, 1.0]` when `round < p25`
    /// and empirical `item_timings` shows later rounds outperform early rushing.
    /// Smoothly yields gold priority to earlier-maturing core transitions without hard-banning
    /// `B_pin` locking or high-discount closures.
    pub fn early_opportunity_discount(
        &self,
        hero_npc: &str,
        arch_id: &str,
        item_id: &str,
        round: i32,
    ) -> f32 {
        if round <= 0 || round >= 13 {
            return 1.0;
        }
        let timing = self
            .arch_item_timing(hero_npc, arch_id, item_id)
            .cloned()
            .or_else(|| self.global_item_timing(item_id));
        let Some(t) = timing else {
            return 1.0;
        };
        let p25 = t.p25_round as i32;
        if round >= p25 || p25 <= 1 {
            return 1.0;
        }
        let early_gap = (p25 - round) as f32;
        let wr_gap = (t.mid_wr.max(t.late_wr) - t.early_wr).clamp(0.0, 12.0);
        // Smooth decay: mild baseline `0.07/round` + empirical WR-gap slope, floored at `0.35`
        (1.0 - early_gap * (0.07 + 0.015 * wr_gap)).clamp(0.35, 1.0)
    }

    /// Universal rhythm maturity gate covering ALL categories (Normal big items like Satanic as well as Antiques).
    /// Returns `true` when empirical `item_timings` proves the item matures late AND rushing it early
    /// suffers a severe win-rate penalty (`p50 >= 10 && round < p25 && max(mid_wr, late_wr) >= early_wr + 4.0`).
    pub fn is_early_maturity_trap(
        &self,
        hero_npc: &str,
        arch_id: &str,
        item_id: &str,
        round: i32,
    ) -> bool {
        if round <= 0 || round >= 13 {
            return false;
        }
        let timing = self
            .arch_item_timing(hero_npc, arch_id, item_id)
            .cloned()
            .or_else(|| self.global_item_timing(item_id));
        let Some(t) = timing else {
            return false;
        };
        t.p50_round >= 10
            && round < t.p25_round as i32
            && t.mid_wr.max(t.late_wr) >= t.early_wr + 4.0
    }

    /// Data-driven gate for late-scaling antiques (e.g. high-cost endgame antiques):
    /// returns `true` ONLY when empirical Diff-5 `item_timings` proves BOTH:
    /// 1. Global cross-archetype consensus confirms the item is genuinely late-scaling
    ///    (`global.p50_round >= 10 && global.late_wr >= global.early_wr + 2.0`, immune to small-n
    ///    single-archetype noise such as 7-game Devil's Will samples), AND
    /// 2. Current `round` (`1..14`) is clearly earlier than the effective archetype/global power spike
    ///    (`eff_p50 >= 10 && round + 2 < eff_p50`).
    ///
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
    /// For regular items (excluding dedicated socket tools, Shard/Scepter, and souvenirs),
    /// applies Empirical Bayes shrinkage `w = n / (n + 40.0)` toward `win_model.json` item effect
    /// so small-sample LTO entries cannot saturate at the `±12.0` clamp wall.
    pub fn arch_lto_delta(&self, hero_npc: &str, arch_id: &str, item_id: &str) -> Option<f32> {
        let raw_opt = if arch_id.starts_with("neutral:") {
            // Aghanim's Shard and Scepter modify the current hero's abilities, not the neutral
            // souvenir, so never average across foreign heroes' global neutral `lto_stats`.
            if matches!(
                item_id,
                "item_aghanims_shard" | "item_ultimate_scepter" | "item_ultimate_scepter_2"
            ) {
                if let Some(hero) = self.hero(hero_npc) {
                    let mut w_sum = 0.0f32;
                    let mut v_sum = 0.0f32;
                    for a in &hero.build_archetypes {
                        if let Some(&v) = a.lto_stats.get(item_id) {
                            if v.is_finite() {
                                let w = if a.clear_share > 0.0 {
                                    a.clear_share
                                } else {
                                    a.sample_n.max(1) as f32
                                };
                                w_sum += w;
                                v_sum += w * v;
                            }
                        }
                    }
                    if w_sum > 0.0 {
                        return Some(v_sum / w_sum);
                    }
                    if let Some(primary) = hero.build_archetypes.first() {
                        if let Some(&v) = primary.lto_stats.get(item_id) {
                            if v.is_finite() {
                                return Some(v);
                            }
                        }
                    }
                }
            }
            self.neutral_archetype(arch_id)
                .and_then(|n| n.lto_stats.get(item_id).copied())
        } else {
            self.build_archetype(hero_npc, arch_id)
                .and_then(|a| a.lto_stats.get(item_id).copied())
        };

        let raw = raw_opt?;
        if !raw.is_finite() {
            return None;
        }
        let is_special_lto = item_id.starts_with("socket_tool_")
            || matches!(
                item_id,
                "item_aghanims_shard"
                    | "item_ultimate_scepter"
                    | "item_ultimate_scepter_2"
                    | "item_dark_carnival_socket_tool_upgrade"
                    | "item_dark_carnival_socket_tool_cleanse"
                    | "item_dark_carnival_socket_tool_extract"
                    | "item_dark_carnival_socket_tool_duplicate"
            )
            || self.souvenir(item_id).is_some();
        if is_special_lto {
            return Some(raw);
        }
        let canonical = self.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        let sample_n = self
            .arch_item_stat(hero_npc, arch_id, canonical)
            .map(|s| s.sample_n)
            .unwrap_or(0) as f32;
        let w = sample_n / (sample_n + 40.0);
        let prior = crate::core::midway::win_model_item_eb(hero_npc, canonical).unwrap_or(0.0);
        Some(w * raw + (1.0 - w) * prior)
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

    /// Empirical stacking profile for an affix ID or short ID.
    pub fn affix_stack_stat(&self, affix_id_or_short: &str) -> Option<&AffixStackStat> {
        let short = affix_id_or_short
            .trim()
            .trim_start_matches("item_dark_carnival_affix_");
        self.raw.affix_stack_stats.get(short)
    }

    /// Marginal value multiplier for a 2nd+ copy of `affix_id_or_short` (`1.0` when no decay observed).
    pub fn affix_stack_decay(&self, affix_id_or_short: &str) -> f32 {
        self.affix_stack_stat(affix_id_or_short)
            .map(|s| s.stack_decay.clamp(0.0, 1.0))
            .unwrap_or(1.0)
    }

    /// Effective stack cap for `affix_id_or_short` (`99` when unconstrained).
    pub fn affix_max_effective_stacks(&self, affix_id_or_short: &str) -> u8 {
        self.affix_stack_stat(affix_id_or_short)
            .map(|s| s.max_effective_stacks.max(1))
            .unwrap_or(99)
    }

    /// Three-level counterfactual missing-item drop `D_miss in [-0.5, +0.5]`
    /// (probability scale; preserves R4~R6 antique engine):
    /// 1. Matched `ArchKit` (`|kit_ctx ∩ kit.items| >= 5`) -> `kit.slot_miss_drop[i]`
    /// 2. Archetype `item_stats[item_id].miss_drop` (when MH counterfactual data is present)
    /// 3. Bounded cleared-share prior `mu_0 = (0.18 * clear_share_01).clamp(0.0, 0.14)` (`0.0` when absent).
    pub fn item_miss_drop(
        &self,
        hero_npc: &str,
        arch_id: &str,
        kit_ctx: &[String],
        item_id: &str,
    ) -> f32 {
        let canonical = self.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);

        if kit_ctx.len() >= 5 {
            let mut best_match: Option<(usize, f32)> = None;
            for kit in self.arch_kits(hero_npc, arch_id) {
                if kit.slot_miss_drop.len() != 6 {
                    continue;
                }
                let overlap = kit
                    .items
                    .iter()
                    .filter(|kid| {
                        kit_ctx.iter().any(|c| {
                            let cc = self.item(c).map(|i| i.id.as_str()).unwrap_or(c.as_str());
                            cc == kid.as_str()
                        })
                    })
                    .count();
                if overlap >= 5 {
                    if let Some(pos) = kit.items.iter().position(|kid| kid == canonical) {
                        if best_match.is_none_or(|(best_ov, _)| overlap > best_ov) {
                            best_match = Some((overlap, kit.slot_miss_drop[pos]));
                        }
                    }
                }
            }
            if let Some((_, d_kit)) = best_match {
                return if d_kit.is_finite() {
                    d_kit.clamp(-0.5, 0.5)
                } else {
                    0.0
                };
            }
        }

        if let Some(st) = self.arch_item_stat(hero_npc, arch_id, canonical) {
            let prior = if st.sample_n > 0 && st.pick_rate.is_finite() {
                (0.18 * st.pick_rate.clamp(0.0, 1.0)).clamp(0.0, 0.14)
            } else {
                0.0
            };
            if (st.miss_eff_n > 0 || st.miss_drop != 0.0) && st.miss_drop.is_finite() {
                let eff_n = st.miss_eff_n as f32;
                let w = eff_n / (eff_n + 15.0);
                let shrunk = w * st.miss_drop + (1.0 - w) * prior;
                return shrunk.clamp(-0.5, 0.5);
            }
            if st.sample_n > 0 && st.pick_rate.is_finite() {
                return prior;
            }
        }

        0.0
    }

    /// Compute counterfactual `miss_drop`-driven four-tier priorities (`T0..=T3`) for any
    /// 6-slot kit or custom starred target set (zero artificial budget caps, zero single-item hardcoding).
    pub fn compute_kit_tiers(
        &self,
        hero_npc: &str,
        arch_id: &str,
        item_ids: &[String],
    ) -> HashMap<String, KitTier> {
        let mut tiers: HashMap<String, KitTier> = HashMap::with_capacity(item_ids.len());
        if item_ids.is_empty() {
            return tiers;
        }

        // Deduplicate preserving order
        let mut unique_ids: Vec<&str> = Vec::with_capacity(item_ids.len());
        for id in item_ids {
            if !unique_ids.contains(&id.as_str()) {
                unique_ids.push(id.as_str());
            }
        }

        struct TierEntry<'a> {
            id: &'a str,
            miss_drop: f32,
            p50_round: u8,
            cost: i32,
        }

        let entries: Vec<TierEntry<'_>> = unique_ids
            .iter()
            .map(|&id| {
                let it = self.item(id);
                let cost = it.map(|x| x.cost).unwrap_or(0);
                let is_boots = it.is_some_and(|x| x.is_boots);
                let p50_round = self
                    .arch_item_timing(hero_npc, arch_id, id)
                    .map(|t| t.p50_round)
                    .or_else(|| self.global_item_timing(id).map(|t| t.p50_round))
                    .unwrap_or(99);
                let raw_drop = self.item_miss_drop(hero_npc, arch_id, item_ids, id);
                // Custom off-template starred core items absent from archetype stats receive
                // a core-grade floor so user-starred items are never demoted to T3 junk.
                let miss_drop = if raw_drop <= 0.0
                    && !is_boots
                    && cost >= 2400
                    && self.arch_item_stat(hero_npc, arch_id, id).is_none()
                {
                    0.045
                } else {
                    raw_drop
                };
                TierEntry {
                    id,
                    miss_drop,
                    p50_round,
                    cost,
                }
            })
            .collect();

        // Identify the overall `D_i` Top-1 item (which is protected from being demoted into T0).
        let top1_id = entries
            .iter()
            .min_by(|a, b| {
                b.miss_drop
                    .total_cmp(&a.miss_drop)
                    .then_with(|| a.p50_round.cmp(&b.p50_round))
                    .then_with(|| a.cost.cmp(&b.cost))
                    .then_with(|| a.id.cmp(b.id))
            })
            .map(|e| e.id);

        // 1. T0 (`<= 1` item): `cost <= 2200 && (1..=3).contains(&p50_round)` and NOT `D_i` Top-1.
        let t0_candidate = entries
            .iter()
            .filter(|e| {
                e.cost <= 2200
                    && (1..=3).contains(&e.p50_round)
                    && Some(e.id) != top1_id
            })
            .min_by(|a, b| {
                a.p50_round
                    .cmp(&b.p50_round)
                    .then_with(|| a.cost.cmp(&b.cost))
                    .then_with(|| a.id.cmp(b.id))
            });

        if let Some(t0) = t0_candidate {
            tiers.insert(t0.id.to_string(), KitTier::T0);
        }

        // 2. Rank remaining items by `D_i` DESC (tie-break: `p50_round` ASC, `cost` ASC, `id` ASC).
        let mut ranked: Vec<&TierEntry<'_>> = entries
            .iter()
            .filter(|e| !tiers.contains_key(e.id))
            .collect();
        ranked.sort_by(|a, b| {
            b.miss_drop
                .total_cmp(&a.miss_drop)
                .then_with(|| a.p50_round.cmp(&b.p50_round))
                .then_with(|| a.cost.cmp(&b.cost))
                .then_with(|| a.id.cmp(b.id))
        });

        // 3. Assign T1: Top-1 mandatory; #2 if `D_2 >= 0.035`; #3 if #2 is T1 and `(D_3 >= 0.075 || D_3 >= 0.70 * D_1)`.
        let d1 = ranked.first().map(|e| e.miss_drop).unwrap_or(0.0);
        let mut t1_count = 0usize;
        for (idx, e) in ranked.iter().enumerate() {
            let enter_t1 = match idx {
                0 => true,
                1 => e.miss_drop >= 0.035,
                2 => t1_count == 2 && (e.miss_drop >= 0.075 || (d1 > 0.0 && e.miss_drop >= 0.70 * d1)),
                _ => false,
            };
            if enter_t1 {
                tiers.insert(e.id.to_string(), KitTier::T1);
                t1_count += 1;
            }
        }

        // 4. Assign T2 (`D_i >= 0.025` up to 2 items, guaranteed at least 1 when unassigned remain) and T3 (remainder).
        let mut t2_count = 0usize;
        for e in &ranked {
            if tiers.contains_key(e.id) {
                continue;
            }
            if t2_count == 0 || (t2_count < 2 && e.miss_drop >= 0.025) {
                tiers.insert(e.id.to_string(), KitTier::T2);
                t2_count += 1;
            } else {
                tiers.insert(e.id.to_string(), KitTier::T3);
            }
        }

        tiers
    }

    /// Lookup `KitTier` for a single item inside a kit or starred target list.
    pub fn item_kit_tier(
        &self,
        hero_npc: &str,
        arch_id: &str,
        kit_items: &[String],
        item_id: &str,
    ) -> KitTier {
        self.compute_kit_tiers(hero_npc, arch_id, kit_items)
            .get(item_id)
            .copied()
            .unwrap_or(KitTier::T2)
    }

    /// Cluster the hero's skill pool for `(hero_npc, arch_id)` into `CoreSkill` (1..=2),
    /// `SupportSkill`, and `OffBuildSkill` from cleared-run `aug_stats` shares `S_aug in [0, 100]`:
    /// - `#1` skill by `Sum_S` -> `CoreSkill(1.0)`
    /// - `#2` skill if `Sum_S >= 0.45 * Sum_1 && Max_S >= 20.0` -> `CoreSkill(0.7)`
    /// - Remaining skills: `Max_S >= 15.0` -> `SupportSkill`, else `OffBuildSkill`.
    pub fn classify_arch_skills(&self, hero_npc: &str, arch_id: &str) -> ArchSkillProfile {
        let mut profile = ArchSkillProfile::default();
        let aug_stats: Option<&BTreeMap<String, f32>> = if arch_id.starts_with("neutral:") {
            self.neutral_hero_override(arch_id, hero_npc)
                .filter(|ov| !ov.aug_stats.is_empty())
                .map(|ov| &ov.aug_stats)
                .or_else(|| self.neutral_archetype(arch_id).map(|n| &n.aug_stats))
        } else {
            self.build_archetype(hero_npc, arch_id).map(|a| &a.aug_stats)
        };
        let Some(stats) = aug_stats else {
            return profile;
        };

        // Neutral souvenir archetypes: promote the bound souvenir's own derived affixes into CoreSkill!
        let bound_relic_target = arch_id
            .strip_prefix("neutral:")
            .map(|s| format!("item_dark_carnival_relic_{s}"));

        // Per target skill (or bound souvenir): (sum_s, max_s)
        let mut by_target: HashMap<String, (f32, f32)> = HashMap::new();
        for (short, &s_aug) in stats {
            if !s_aug.is_finite() || s_aug <= 0.0 {
                continue;
            }
            let Some(af) = self.affix(short) else {
                continue;
            };
            let tgt = af.target.trim();
            if tgt.is_empty() || matches!(af.pool.as_str(), "Item" | "Eldritch" | "EventNPC") {
                continue;
            }
            if af.pool == "Souvenir" {
                if bound_relic_target.as_deref() != Some(tgt) {
                    continue;
                }
            } else if !af.hero.is_empty() && af.hero != hero_npc {
                continue;
            }
            let entry = by_target.entry(tgt.to_string()).or_insert((0.0, 0.0));
            entry.0 += s_aug;
            entry.1 = entry.1.max(s_aug);
        }

        if by_target.is_empty() {
            return profile;
        }

        let mut ranked: Vec<(String, f32, f32)> = by_target
            .into_iter()
            .map(|(tgt, (sum_s, max_s))| (tgt, sum_s, max_s))
            .collect();
        ranked.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        });

        let sum1 = ranked.first().map(|r| r.1).unwrap_or(0.0);
        let all_targets: Vec<String> = ranked.iter().map(|r| r.0.clone()).collect();
        for (idx, (tgt, sum_s, max_s)) in ranked.into_iter().enumerate() {
            if idx == 0 && sum_s > 0.0 {
                profile.core_skills.push((tgt, 1.0));
            } else if idx == 1 && sum_s >= 0.45 * sum1 && max_s >= 20.0 {
                profile.core_skills.push((tgt, 0.7));
            } else if max_s >= 15.0 {
                profile.support_skills.push(tgt);
            } else {
                profile.off_build_skills.push(tgt);
            }
        }

        // Signature-skill guarantee: when an archetype ID explicitly names one of the hero's
        // skills (e.g. `mars_mars_gods_rebuke` -> `mars_gods_rebuke_dc`,
        // `troll_warlord_troll_warlord_fervor` -> `troll_warlord_fervor`,
        // `crystal_maiden_crystal_maiden_frostbite` -> `crystal_maiden_frostbite_dc`),
        // ensure that signature skill is ALWAYS in `core_skills` even if `sum_s` ranked #3+.
        if !arch_id.starts_with("neutral:") {
            let hero_short = hero_npc.strip_prefix("npc_dota_hero_").unwrap_or(hero_npc);
            let mut slug = arch_id
                .strip_prefix(&format!("{hero_short}_"))
                .unwrap_or(arch_id);
            // Strip optional trailing numeric variant suffix (`_2`, `_3`, `_4`)
            if let Some((head, tail)) = slug.rsplit_once('_') {
                if tail.len() == 1 && tail.chars().all(|c| c.is_ascii_digit()) {
                    slug = head;
                }
            }
            for role_pfx in ["phys_", "magic_", "tank_", "support_"] {
                if let Some(rest) = slug.strip_prefix(role_pfx) {
                    slug = rest;
                    break;
                }
            }
            if let Some(rest) = slug.strip_prefix(&format!("{hero_short}_")) {
                slug = rest;
            }
            if slug.len() >= 3 && !hero_short.starts_with(slug) {
                let hero_pfx = format!("{hero_short}_");
                let slug_norm = slug.strip_suffix("_dc").unwrap_or(slug);
                let mut exact_matches: Vec<&str> = Vec::new();
                let mut fuzzy_matches: Vec<&str> = Vec::new();
                for tgt in &all_targets {
                    let tgt_body = tgt.strip_prefix(&hero_pfx).unwrap_or(tgt.as_str());
                    let tgt_norm = tgt_body.strip_suffix("_dc").unwrap_or(tgt_body);
                    if tgt_norm == slug_norm {
                        exact_matches.push(tgt.as_str());
                    } else if tgt_norm.starts_with(&format!("{slug_norm}_"))
                        || slug_norm.starts_with(&format!("{tgt_norm}_"))
                        || tgt_norm.ends_with(&format!("_{slug_norm}"))
                    {
                        fuzzy_matches.push(tgt.as_str());
                    }
                }
                let sig_opt = if exact_matches.len() == 1 {
                    Some(exact_matches[0].to_string())
                } else if exact_matches.is_empty() && fuzzy_matches.len() == 1 {
                    Some(fuzzy_matches[0].to_string())
                } else {
                    None
                };
                if let Some(sig_tgt) = sig_opt {
                    if !profile.core_skills.iter().any(|(s, _)| s == &sig_tgt) {
                        profile.support_skills.retain(|s| s != &sig_tgt);
                        profile.off_build_skills.retain(|s| s != &sig_tgt);
                        profile.core_skills.push((sig_tgt, 0.85));
                    }
                }
            }
        }

        profile
    }

    /// Classify an individual affix into `(SkillAffinity, core_rank_weight)` for `(hero_npc, arch_id)`.
    /// Single hero-skill affixes with `S_aug < 5%` demote by one tier; universal pool `>= 8%` -> `SupportSkill`.
    pub fn classify_affix_affinity(
        &self,
        hero_npc: &str,
        arch_id: &str,
        profile: &ArchSkillProfile,
        affix_id: &str,
    ) -> (SkillAffinity, f32) {
        let Some(af) = self.affix(affix_id) else {
            return (SkillAffinity::SupportSkill, 0.0);
        };
        if af.pool == "Eldritch" {
            return (SkillAffinity::OffBuildSkill, 0.0);
        }
        if af.pool == "EventNPC" {
            return (SkillAffinity::General, 0.0);
        }
        // Neutral souvenir archetypes bind their premise souvenir's derived affixes as CoreSkill.
        if let Some(souv_short) = arch_id.strip_prefix("neutral:") {
            let bound_target = format!("item_dark_carnival_relic_{souv_short}");
            if af.pool == "Souvenir" && af.target.trim() == bound_target {
                return (SkillAffinity::CoreSkill, 1.0);
            }
        }
        if !af.hero.is_empty() && af.hero != hero_npc {
            return (SkillAffinity::OffBuildSkill, 0.0);
        }
        let share_opt = self.arch_aug_clear_share(hero_npc, arch_id, &af.short);
        if !af.target.trim().is_empty()
            && !matches!(af.pool.as_str(), "Item" | "EventNPC" | "Souvenir")
        {
            let (aff, weight) = profile.classify_skill(af.target.trim());
            // Own-hero basic ability affixes with strictly positive excess WR lift (`win_delta > baseline`)
            // must NEVER be demoted to `OffBuildSkill` solely due to `< 5%` pick share.
            let is_own_basic_positive = af.pool == "Ability"
                && !af.hero.is_empty()
                && af.hero == hero_npc
                && self.arch_aug_excess_utility(hero_npc, arch_id, &af.short) > 0.0;
            let low_single = share_opt.is_some_and(|s| s < 5.0) && !is_own_basic_positive;
            return match aff {
                SkillAffinity::CoreSkill => {
                    if low_single {
                        (SkillAffinity::SupportSkill, 0.0)
                    } else {
                        (SkillAffinity::CoreSkill, weight)
                    }
                }
                SkillAffinity::SupportSkill => {
                    if low_single {
                        (SkillAffinity::OffBuildSkill, 0.0)
                    } else {
                        (SkillAffinity::SupportSkill, 0.0)
                    }
                }
                SkillAffinity::General => (SkillAffinity::General, 0.0),
                SkillAffinity::OffBuildSkill => (SkillAffinity::OffBuildSkill, 0.0),
            };
        }
        match share_opt {
            Some(s) if s < 8.0 => (SkillAffinity::OffBuildSkill, 0.0),
            _ => (SkillAffinity::SupportSkill, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arch_item_stat_and_kit_serde_backward_compat() {
        let legacy_stat_json = r#"{"score":4.2,"eq_delta":8.7,"pick_rate":0.62,"sample_n":140}"#;
        let st: ArchItemStat =
            serde_json::from_str(legacy_stat_json).expect("legacy ArchItemStat must deserialize");
        assert!((st.pick_rate - 0.62).abs() < 1e-6);
        assert_eq!(st.sample_n, 140);
        assert_eq!(st.miss_drop, 0.0);
        assert_eq!(st.miss_eff_n, 0);

        let legacy_kit_json = r#"{
            "items":["a","b","c","d","e","f"],
            "win_rate":61.5,
            "wr_delta":4.2,
            "pick_pct":18.0,
            "sample_n":55
        }"#;
        let kit: ArchKit =
            serde_json::from_str(legacy_kit_json).expect("legacy ArchKit must deserialize");
        assert!((kit.pick_pct - 18.0).abs() < 1e-6);
        assert_eq!(kit.sample_n, 55);
        assert!(kit.flex_items.is_empty());
        assert!(kit.slot_miss_drop.is_empty());
        let reser = serde_json::to_string(&kit).expect("serialize legacy kit");
        assert!(
            !reser.contains("slot_miss_drop"),
            "empty slot_miss_drop should be skipped during serialization"
        );

        let populated_stat = ArchItemStat {
            pick_rate: 0.62,
            sample_n: 140,
            miss_drop: 0.145,
            miss_eff_n: 92,
        };
        let stat_rt: ArchItemStat =
            serde_json::from_str(&serde_json::to_string(&populated_stat).unwrap()).unwrap();
        assert!((stat_rt.miss_drop - 0.145).abs() < 1e-6);
        assert_eq!(stat_rt.miss_eff_n, 92);

        let populated_kit = ArchKit {
            items: [
                "a".into(),
                "b".into(),
                "c".into(),
                "d".into(),
                "e".into(),
                "f".into(),
            ],
            pick_pct: 18.0,
            sample_n: 55,
            flex_items: vec!["g".into()],
            slot_miss_drop: vec![0.02, 0.15, 0.09, 0.05, 0.03, -0.01],
        };
        let kit_rt: ArchKit =
            serde_json::from_str(&serde_json::to_string(&populated_kit).unwrap()).unwrap();
        assert_eq!(kit_rt, populated_kit);
    }

    #[test]
    fn v05_real_data_counterfactual_tiers_ballista_t1_and_wind_waker_demoted() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        // 1. Shooter kits with high miss_drop Ballista -> T1
        for (hero, arch) in [
            ("npc_dota_hero_snapfire", "snapfire_phys_shredder"),
            ("npc_dota_hero_windrunner", "windrunner_windrunner_powershot_dc"),
            ("npc_dota_hero_hoodwink", "hoodwink_phys_acorn"),
        ] {
            let kit = db
                .arch_kits(hero, arch)
                .iter()
                .filter(|k| k.items.iter().any(|x| x == "item_dc_ballista"))
                .max_by(|a, b| {
                    let da = db.item_miss_drop(hero, arch, &a.items, "item_dc_ballista");
                    let db_v = db.item_miss_drop(hero, arch, &b.items, "item_dc_ballista");
                    da.total_cmp(&db_v)
                })
                .unwrap_or_else(|| panic!("{hero}/{arch} must retain a Ballista kit"));
            assert_eq!(kit.slot_miss_drop.len(), 6);
            let d = db.item_miss_drop(hero, arch, &kit.items, "item_dc_ballista");
            assert!(
                d >= 0.065,
                "{hero}/{arch} ballista miss_drop should exceed 6.5pp bait gate, got {d}"
            );
            let tiers = db.compute_kit_tiers(hero, arch, &kit.items);
            assert_eq!(
                tiers.get("item_dc_ballista").copied(),
                Some(KitTier::T1),
                "{hero}/{arch} ballista must rank T1, tiers={tiers:?}"
            );
        }

        // 2. Luxury Wind Waker on CM Freezing -> miss_drop < 0.05 -> T2/T3 (never T1)
        {
            let (hero, arch) = (
                "npc_dota_hero_crystal_maiden",
                "crystal_maiden_crystal_maiden_freezing",
            );
            let kit = db
                .arch_kits(hero, arch)
                .iter()
                .find(|k| k.items.iter().any(|x| x == "item_wind_waker"))
                .unwrap_or_else(|| panic!("{hero}/{arch} must retain a Wind Waker kit"));
            let d = db.item_miss_drop(hero, arch, &kit.items, "item_wind_waker");
            assert!(
                d < 0.05,
                "{hero}/{arch} wind_waker miss_drop should be < 0.05, got {d}"
            );
            let tiers = db.compute_kit_tiers(hero, arch, &kit.items);
            let ww_tier = tiers.get("item_wind_waker").copied().expect("wind_waker tier");
            assert!(
                matches!(ww_tier, KitTier::T2 | KitTier::T3),
                "{hero}/{arch} wind_waker must land in T2/T3, got {ww_tier:?}"
            );
        }

        // 3. Auto-registered non-dc Valve GSI alias resolves cleanly without hardcoded match arms
        assert_eq!(
            db.item("item_ballista").map(|i| i.id.as_str()),
            Some("item_dc_ballista")
        );
        assert_eq!(
            db.item("item_boots_of_bearing").map(|i| i.id.as_str()),
            Some("item_dc_boots_of_bearing")
        );
    }

    #[test]
    fn screenshot8_windrunner_lv1_gsi_skill_recommendation_regression() {
        use crate::core::midway::mom::game::{Game, Skill};
        use crate::core::midway::mom_engine::{
            embedded_mom_data_zh, recommend_skill_up_gsi_for_arch,
        };

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");
        let mom = embedded_mom_data_zh();

        let wr_game = Game {
            hero: "npc_dota_hero_windrunner".into(),
            level: 1,
            ability_points: Some(1),
            skills: vec![
                Skill {
                    name: "windrunner_shackleshot_dc".into(),
                    level: 0,
                    ult: false,
                    passive: false,
                    active: true,
                },
                Skill {
                    name: "windrunner_powershot_dc".into(),
                    level: 0,
                    ult: false,
                    passive: false,
                    active: true,
                },
                Skill {
                    name: "windrunner_windrun_dc".into(),
                    level: 0,
                    ult: false,
                    passive: false,
                    active: true,
                },
                Skill {
                    name: "windrunner_focusfire_dc".into(),
                    level: 0,
                    ult: true,
                    passive: false,
                    active: true,
                },
            ],
            ..Default::default()
        };

        // Screenshot 8: Powershot archetype at Lv1 MUST recommend W (`windrunner_powershot`),
        // NEVER Q (`windrunner_shackleshot`).
        let ps_hint = recommend_skill_up_gsi_for_arch(
            mom,
            &wr_game,
            &[],
            db.arch_skill_order(
                "npc_dota_hero_windrunner",
                "windrunner_windrunner_powershot_dc",
            ),
        )
        .expect("windrunner powershot lv1 hint");
        assert_eq!(
            bare_skill_slug(&ps_hint.ability_id),
            "windrunner_powershot",
            "Powershot archetype Lv1 must recommend W (windrunner_powershot), got {}",
            ps_hint.ability_id
        );
        assert_ne!(
            bare_skill_slug(&ps_hint.ability_id),
            "windrunner_shackleshot"
        );

        // Focus Fire & Tailwind archetypes at Lv1 must recommend E (`windrunner_windrun`).
        for arch_id in [
            "windrunner_windrunner_focusfire_dc",
            "windrunner_windrunner_tailwind_dc",
        ] {
            let hint = recommend_skill_up_gsi_for_arch(
                mom,
                &wr_game,
                &[],
                db.arch_skill_order("npc_dota_hero_windrunner", arch_id),
            )
            .unwrap_or_else(|| panic!("windrunner {arch_id} lv1 hint"));
            assert_eq!(
                bare_skill_slug(&hint.ability_id),
                "windrunner_windrun",
                "{arch_id} Lv1 must recommend E (windrunner_windrun), got {}",
                hint.ability_id
            );
        }
    }

    #[test]
    fn all_31_heroes_260_skill_orders_satisfy_lv1_and_legality_invariants() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let mut total_all = 0usize;
        let mut total_checked = 0usize;

        let check_seq = |label: &str, hero_npc: &str, order: &[String]| {
            let slots = crate::core::midway::hero_qwer_slots(hero_npc)
                .unwrap_or_else(|| panic!("missing hero_qwer_slots for {hero_npc}"));
            assert_eq!(
                order.len(),
                10,
                "{label}: skill_order must have 10 entries, got {}",
                order.len()
            );
            let lv1_bare = bare_skill_slug(&order[0]);
            assert!(
                !is_lv1_forbidden_skill(lv1_bare),
                "{label}: Lv1 skill {lv1_bare} is in LV1_FORBIDDEN_SKILLS"
            );
            assert_ne!(
                lv1_bare, "lina_fiery_soul",
                "{label}: Lv1 must never be lina_fiery_soul"
            );
            assert_ne!(
                lv1_bare, slots[3],
                "{label}: Lv1 must never be ultimate R ({})",
                slots[3]
            );
            assert!(
                is_legal_10lvl_skill_order(hero_npc, order),
                "{label}: skill_order violates Dota 2 learning rules: {order:?}"
            );
        };

        for hero in &db.raw.heroes {
            for arch in &hero.build_archetypes {
                total_all += 1;
                if let Some(sig) = explicit_arch_signature_basic_skill(&arch.id) {
                    let slots = crate::core::midway::hero_qwer_slots(&hero.npc).unwrap();
                    assert!(
                        slots[0..3].contains(&sig),
                        "Table C mismatch: {} -> {sig} not in {:?}[0..3]",
                        arch.id,
                        slots
                    );
                }
                if hero.npc == "npc_dota_hero_invoker" {
                    continue;
                }
                total_checked += 1;
                check_seq(&format!("build:{}/{}", hero.npc, arch.id), &hero.npc, &arch.skill_order);
            }
            if let Some(ag) = &hero.aghanim_archetype {
                total_all += 1;
                if hero.npc != "npc_dota_hero_invoker" {
                    total_checked += 1;
                    check_seq(&format!("agh:{}/{}", hero.npc, ag.id), &hero.npc, &ag.skill_order);
                }
            }
        }
        for neutral in &db.raw.neutral_archetypes {
            for (hero_npc, ov) in &neutral.by_hero {
                total_all += 1;
                if hero_npc == "npc_dota_hero_invoker" {
                    continue;
                }
                total_checked += 1;
                check_seq(&format!("neutral:{}/{hero_npc}", neutral.id), hero_npc, &ov.skill_order);
            }
        }

        assert_eq!(total_all, 260, "expected 74 build + 31 aghanim + 155 neutral = 260 sequences");
        assert!(total_checked >= 250, "expected >= 250 non-invoker sequences, got {total_checked}");

        let count_by_lv7 = |order: &[String], bare_target: &str| -> usize {
            order[..7]
                .iter()
                .filter(|s| bare_skill_slug(s) == bare_target)
                .count()
        };

        // Mars God's Rebuke: maxes mars_gods_rebuke by Lv7 and opens W at Lv1
        let mars = db
            .arch_skill_order("npc_dota_hero_mars", "mars_mars_gods_rebuke")
            .unwrap();
        assert_eq!(bare_skill_slug(&mars[0]), "mars_gods_rebuke");
        assert_eq!(count_by_lv7(mars, "mars_gods_rebuke"), 4);

        // Oracle Purifying Flames: maxes oracle_purifying_flames by Lv7 and opens E at Lv1
        let oracle = db
            .arch_skill_order("npc_dota_hero_oracle", "oracle_oracle_purifying_flames")
            .unwrap();
        assert_eq!(bare_skill_slug(&oracle[0]), "oracle_purifying_flames");
        assert_eq!(count_by_lv7(oracle, "oracle_purifying_flames"), 4);

        // Hoodwink Phys Acorn: opens Q (hoodwink_acorn_shot) at Lv1 and maxes it by Lv7
        let hw = db
            .arch_skill_order("npc_dota_hero_hoodwink", "hoodwink_phys_acorn")
            .unwrap();
        assert_eq!(bare_skill_slug(&hw[0]), "hoodwink_acorn_shot");
        assert_eq!(count_by_lv7(hw, "hoodwink_acorn_shot"), 4);

        // Gyrocopter Phys Flak: opens E (gyrocopter_flak_cannon) at Lv1 and maxes it by Lv7
        let gyro = db
            .arch_skill_order("npc_dota_hero_gyrocopter", "gyrocopter_phys_flak")
            .unwrap();
        assert_eq!(bare_skill_slug(&gyro[0]), "gyrocopter_flak_cannon");
        assert_eq!(count_by_lv7(gyro, "gyrocopter_flak_cannon"), 4);

        // Muerta Gunslinger: maxes muerta_gunslinger by Lv7 and retains muerta_the_calling at Lv1
        let muerta = db
            .arch_skill_order("npc_dota_hero_muerta", "muerta_muerta_gunslinger_double")
            .unwrap();
        assert_eq!(bare_skill_slug(&muerta[0]), "muerta_the_calling");
        assert_eq!(count_by_lv7(muerta, "muerta_gunslinger"), 4);

        // Lina Phys/Magic Fiery Soul: maxes lina_fiery_soul by Lv7 and retains active waveclear Lv1
        for arch_id in ["lina_phys_fiery", "lina_magic_fiery"] {
            let lina = db.arch_skill_order("npc_dota_hero_lina", arch_id).unwrap();
            assert_ne!(bare_skill_slug(&lina[0]), "lina_fiery_soul");
            assert!(
                matches!(
                    bare_skill_slug(&lina[0]),
                    "lina_dragon_slave" | "lina_light_strike_array"
                ),
                "Lina {arch_id} must open with active waveclear, got {}",
                lina[0]
            );
            assert_eq!(count_by_lv7(lina, "lina_fiery_soul"), 4);
        }

        // Spirit Breaker Charge: opens Greater Bash at Lv1, maxes Charge by Lv7, secondary Greater Bash
        let sb = db
            .arch_skill_order(
                "npc_dota_hero_spirit_breaker",
                "spirit_breaker_spirit_breaker_charge",
            )
            .unwrap();
        assert_eq!(bare_skill_slug(&sb[0]), "spirit_breaker_greater_bash");
        assert_eq!(count_by_lv7(sb, "spirit_breaker_charge_of_darkness"), 4);
        let bash_total = sb
            .iter()
            .filter(|s| bare_skill_slug(s) == "spirit_breaker_greater_bash")
            .count();
        assert_eq!(
            bash_total, 4,
            "Spirit Breaker Charge must secondary-max greater_bash, got {sb:?}"
        );
    }

    #[test]
    fn v077_neutral_shard_scepter_lto_delegates_to_hero_and_canonical_item_id_resolves_all_27_dc() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();

        // 1. Neutral tab Shard/Scepter LTO delta delegates to hero's own archetypes instead of
        //    foreign-hero global neutral `lto_stats`.
        let neutral_global_shard = db
            .neutral_archetype("neutral:side_gunner")
            .and_then(|n| n.lto_stats.get("item_aghanims_shard").copied());
        let ursa_neutral_shard =
            db.arch_lto_delta("npc_dota_hero_ursa", "neutral:side_gunner", "item_aghanims_shard");
        let ursa_hero = db.hero("npc_dota_hero_ursa").unwrap();
        let (mut w_sum, mut v_sum) = (0.0f32, 0.0f32);
        for a in &ursa_hero.build_archetypes {
            if let Some(&v) = a.lto_stats.get("item_aghanims_shard") {
                if v.is_finite() {
                    let w = if a.clear_share > 0.0 {
                        a.clear_share
                    } else {
                        a.sample_n.max(1) as f32
                    };
                    w_sum += w;
                    v_sum += w * v;
                }
            }
        }
        assert!(w_sum > 0.0, "Ursa must have hero-archetype Shard lto_stats");
        let expected_ursa_shard = v_sum / w_sum;
        assert!(
            (ursa_neutral_shard.unwrap() - expected_ursa_shard).abs() < 1e-4,
            "Ursa neutral:side_gunner Shard delta ({ursa_neutral_shard:?}) must match Ursa hero-weighted delta ({expected_ursa_shard}), not global neutral ({neutral_global_shard:?})"
        );
        if let Some(g) = neutral_global_shard {
            assert!(
                (ursa_neutral_shard.unwrap() - g).abs() > 0.5,
                "expected Ursa Shard delta to differ from cross-hero neutral average"
            );
        }

        // 2. Canonical item ID resolves all 27 `item_dc_*` non-dc GSI aliases + toggle suffixes.
        let dc_items: Vec<&str> = db
            .raw
            .items
            .iter()
            .map(|it| it.id.as_str())
            .filter(|id| id.starts_with("item_dc_"))
            .collect();
        assert_eq!(dc_items.len(), 27, "expected 27 canonical item_dc_* items");
        for &dc_id in &dc_items {
            let slug = dc_id.strip_prefix("item_dc_").unwrap();
            let raw_gsi = format!("item_{slug}");
            assert_eq!(
                db.canonical_item_id(&raw_gsi),
                dc_id,
                "raw GSI alias {raw_gsi} must canonicalize to {dc_id}"
            );
            assert_eq!(db.canonical_item_id(dc_id), dc_id);
        }
        assert_eq!(db.canonical_item_id("item_vambrace_str"), "item_dc_vambrace");
        assert_eq!(db.canonical_item_id("item_vambrace_agi"), "item_dc_vambrace");
        assert_eq!(db.canonical_item_id("item_dc_vambrace_int"), "item_dc_vambrace");
        assert_eq!(db.canonical_item_id("item_power_treads_agi"), "item_power_treads");
        assert_eq!(db.canonical_item_id("item_apex_int"), "item_dc_apex");
    }
}
