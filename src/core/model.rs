use crate::core::i18n::{dim_name_i18n, hero_name, role_name_i18n, tr, Language, LanguagePref, UiKey};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// 6-dimensional tactical composition vector labels (localized via `i18n::dim_name_i18n`).
pub fn dim_name(idx: usize, lang: Language) -> &'static str {
    dim_name_i18n(idx, lang)
}

pub fn role_name(idx: usize, lang: Language) -> &'static str {
    role_name_i18n(idx, lang)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaMatrix {
    pub schema_version: u32,
    pub source: String,
    pub updated_at: String,
    pub heroes: Vec<HeroData>,
}

impl MetaMatrix {
    /// Ensure every hero present in `baseline` (e.g. Valve/Midway-only heroes like `id=150 贝克斯`
    /// not yet returned by OpenDota) exists in `self.heroes`.
    pub fn merge_missing_heroes_from(&mut self, baseline: &MetaMatrix) {
        let mut existing_ids: HashSet<u16> = self.heroes.iter().map(|h| h.id).collect();
        let mut existing_npcs: HashSet<String> = self
            .heroes
            .iter()
            .map(|h| h.npc.to_ascii_lowercase())
            .collect();
        let mut added = false;
        for h in &baseline.heroes {
            let npc_lower = h.npc.to_ascii_lowercase();
            if !existing_ids.contains(&h.id) && !existing_npcs.contains(&npc_lower) {
                self.heroes.push(h.clone());
                existing_ids.insert(h.id);
                existing_npcs.insert(npc_lower);
                added = true;
            }
        }
        if added {
            self.heroes.sort_by_key(|h| h.id);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeroData {
    pub id: u16,
    pub npc: String,
    pub en: String,
    pub zh: String,
    pub aliases: Vec<String>,
    /// Role suitability weights for positions 1..=5 (0.0..=1.0).
    pub roles_w: [f32; 5],
    /// 6-dimensional tactical capability vector (0.0..=1.0).
    pub dims: [f32; 6],
    /// High-MMR base winrate (0.0..=1.0).
    pub winrate: f32,
    pub picks: u32,
    /// Compact matchup rows: [vs_hero_id, games_played, wins]
    pub matchups: Vec<[u32; 3]>,
}

impl HeroData {
    pub fn display_name(&self, lang: Language) -> &str {
        match lang {
            Language::ZhCn | Language::ZhTw => &self.zh,
            _ => &self.en,
        }
    }

    pub fn localized_name(&self, lang: Language) -> String {
        hero_name(lang, &self.npc, &self.zh, &self.en)
    }
}

/// Fast indexed lookup wrapper around MetaMatrix.
#[derive(Debug, Clone)]
pub struct HeroDb {
    pub matrix: MetaMatrix,
    pub by_id: HashMap<u16, usize>,
    pub by_npc: HashMap<String, u16>,
    /// (hero_id, vs_hero_id) -> (games, wins)
    pub matchup_map: HashMap<(u16, u16), (u32, u32)>,
}

impl HeroDb {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let matrix: MetaMatrix =
            serde_json::from_slice(bytes).map_err(|e| format!("Invalid meta_matrix.json: {e}"))?;
        Ok(Self::from_matrix(matrix))
    }

    /// Load `HeroDb` using `embedded_bytes` as the authoritative baseline:
    /// - Only adopts `local_bytes` if it parses cleanly, has `>= 100` heroes, matches or exceeds
    ///   `schema_version`, and its `updated_at` is not older than the embedded baseline.
    /// - Always merges any hero present in `embedded_bytes` but missing from `local_bytes`
    ///   (such as `id=150 贝克斯`), so stale v0.2.4 caches or OpenDota refreshes never erase portraits.
    pub fn load_with_embedded_baseline(
        local_bytes: Option<&[u8]>,
        embedded_bytes: &[u8],
    ) -> Result<Self, String> {
        let embedded: MetaMatrix = serde_json::from_slice(embedded_bytes)
            .map_err(|e| format!("Invalid embedded meta_matrix.json: {e}"))?;
        if let Some(bytes) = local_bytes {
            if let Ok(mut local) = serde_json::from_slice::<MetaMatrix>(bytes) {
                if local.heroes.len() >= 100
                    && local.schema_version >= embedded.schema_version
                    && local.updated_at >= embedded.updated_at
                {
                    local.merge_missing_heroes_from(&embedded);
                    return Ok(Self::from_matrix(local));
                }
            }
        }
        Ok(Self::from_matrix(embedded))
    }

    pub fn from_matrix(matrix: MetaMatrix) -> Self {
        let mut by_id = HashMap::with_capacity(matrix.heroes.len());
        let mut by_npc = HashMap::with_capacity(matrix.heroes.len());
        let mut matchup_map = HashMap::with_capacity(matrix.heroes.len() * 100);

        for (idx, h) in matrix.heroes.iter().enumerate() {
            by_id.insert(h.id, idx);
            by_npc.insert(h.npc.to_ascii_lowercase(), h.id);
            for &[vs, games, wins] in &h.matchups {
                matchup_map.insert((h.id, vs as u16), (games, wins));
            }
        }

        Self {
            matrix,
            by_id,
            by_npc,
            matchup_map,
        }
    }

    pub fn hero(&self, id: u16) -> Option<&HeroData> {
        self.by_id.get(&id).and_then(|&i| self.matrix.heroes.get(i))
    }

    pub fn hero_id_by_npc(&self, npc: &str) -> Option<u16> {
        let lower = npc.trim().to_ascii_lowercase();
        if let Some(&id) = self.by_npc.get(&lower) {
            return Some(id);
        }
        let prefixed = format!("npc_dota_hero_{lower}");
        self.by_npc.get(&prefixed).copied()
    }

    pub fn matchup(&self, hero_id: u16, vs_id: u16) -> Option<(u32, u32)> {
        if let Some(&v) = self.matchup_map.get(&(hero_id, vs_id)) {
            return Some(v);
        }
        // Symmetric fallback if reverse entry exists
        self.matchup_map
            .get(&(vs_id, hero_id))
            .map(|&(g, w)| (g, g.saturating_sub(w)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Radiant,
    Dire,
}

impl Side {
    pub fn opposite(self) -> Self {
        match self {
            Side::Radiant => Side::Dire,
            Side::Dire => Side::Radiant,
        }
    }

    pub fn zh(self) -> &'static str {
        self.label(Language::ZhCn)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Side::Radiant => tr(lang, UiKey::SideRadiant),
            Side::Dire => tr(lang, UiKey::SideDire),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DraftMode {
    #[default]
    AllPick,
    CaptainsMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DraftAction {
    #[default]
    Pick,
    Ban,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncSource {
    #[default]
    Waiting,
    GsiSpectator,
    GsiPlayer,
    VisionAuto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CmStep {
    /// 1-based step index (1..=24)
    pub step: u8,
    /// Phase number (1..=3)
    pub phase: u8,
    /// true = First Pick team, false = Second Pick team
    pub is_first_pick: bool,
    pub action: DraftAction,
}

/// Official Valve Dota 2 Patch 7.34+ / 7.36 / 7.37 Captain's Mode 24-step sequence:
/// - Phase 1 Bans (7 steps): First=3, Second=4 -> F-S-S-F-S-S-F
/// - Phase 1 Picks (2 steps): First=1, Second=1 -> F-S
/// - Phase 2 Bans (3 steps): First=2, Second=1 -> F-F-S
/// - Phase 2 Picks (6 steps): First=3, Second=3 -> S-F-F-S-S-F
/// - Phase 3 Bans (4 steps): First=2, Second=2 -> F-S-S-F
/// - Phase 3 Picks (2 steps): First=1, Second=1 -> F-S
///
/// Total = 14 Bans (7 per team) + 10 Picks (5 per team) = 24 steps.
pub const CM_SEQUENCE_24: [CmStep; 24] = [
    // Phase 1 Bans (1..=7): F-S-S-F-S-S-F
    CmStep { step: 1, phase: 1, is_first_pick: true, action: DraftAction::Ban },
    CmStep { step: 2, phase: 1, is_first_pick: false, action: DraftAction::Ban },
    CmStep { step: 3, phase: 1, is_first_pick: false, action: DraftAction::Ban },
    CmStep { step: 4, phase: 1, is_first_pick: true, action: DraftAction::Ban },
    CmStep { step: 5, phase: 1, is_first_pick: false, action: DraftAction::Ban },
    CmStep { step: 6, phase: 1, is_first_pick: false, action: DraftAction::Ban },
    CmStep { step: 7, phase: 1, is_first_pick: true, action: DraftAction::Ban },
    // Phase 1 Picks (8..=9): F-S
    CmStep { step: 8, phase: 1, is_first_pick: true, action: DraftAction::Pick },
    CmStep { step: 9, phase: 1, is_first_pick: false, action: DraftAction::Pick },
    // Phase 2 Bans (10..=12): F-F-S
    CmStep { step: 10, phase: 2, is_first_pick: true, action: DraftAction::Ban },
    CmStep { step: 11, phase: 2, is_first_pick: true, action: DraftAction::Ban },
    CmStep { step: 12, phase: 2, is_first_pick: false, action: DraftAction::Ban },
    // Phase 2 Picks (13..=18): S-F-F-S-S-F
    CmStep { step: 13, phase: 2, is_first_pick: false, action: DraftAction::Pick },
    CmStep { step: 14, phase: 2, is_first_pick: true, action: DraftAction::Pick },
    CmStep { step: 15, phase: 2, is_first_pick: true, action: DraftAction::Pick },
    CmStep { step: 16, phase: 2, is_first_pick: false, action: DraftAction::Pick },
    CmStep { step: 17, phase: 2, is_first_pick: false, action: DraftAction::Pick },
    CmStep { step: 18, phase: 2, is_first_pick: true, action: DraftAction::Pick },
    // Phase 3 Bans (19..=22): F-S-S-F
    CmStep { step: 19, phase: 3, is_first_pick: true, action: DraftAction::Ban },
    CmStep { step: 20, phase: 3, is_first_pick: false, action: DraftAction::Ban },
    CmStep { step: 21, phase: 3, is_first_pick: false, action: DraftAction::Ban },
    CmStep { step: 22, phase: 3, is_first_pick: true, action: DraftAction::Ban },
    // Phase 3 Picks (23..=24): F-S
    CmStep { step: 23, phase: 3, is_first_pick: true, action: DraftAction::Pick },
    CmStep { step: 24, phase: 3, is_first_pick: false, action: DraftAction::Pick },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveTurn {
    pub side: Side,
    pub action: DraftAction,
    /// 1-based CM step number (1..=24) when in Captain's Mode
    pub step_num: Option<u8>,
    /// Active team remaining seconds from GSI when available
    pub time_remaining: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotTarget {
    RadiantPick(usize), // 0..5
    DirePick(usize),    // 0..5
    RadiantBan(usize),  // 0..7
    DireBan(usize),     // 0..7
}

#[derive(Debug, Clone)]
pub struct DraftState {
    pub mode: DraftMode,
    pub sync_source: SyncSource,
    /// Player's own side when playing; None when spectating / watching DotaTV
    pub my_side: Option<Side>,
    /// Which team has First Pick in Captain's Mode (default Radiant)
    pub first_pick_side: Side,
    /// Optional manual perspective override in Spectator mode
    pub spectator_perspective: Option<Side>,
    /// 5 Radiant hero pick slots (0..5)
    pub radiant_picks: [Option<u16>; 5],
    /// 5 Dire hero pick slots (0..5)
    pub dire_picks: [Option<u16>; 5],
    /// Up to 7 Radiant ban slots (CM team2 bans or AP banned strip left half)
    pub radiant_bans: [Option<u16>; 7],
    /// Up to 7 Dire ban slots (CM team3 bans or AP banned strip right half)
    pub dire_bans: [Option<u16>; 7],
    /// Additional All Pick pre-game bans (overflow or non-sided bans)
    pub extra_bans: Vec<u16>,
    /// Live turn state pushed directly from Valve GSI `draft` block
    pub gsi_turn: Option<ActiveTurn>,
    /// Optional target role filter: None = Auto best open role, Some(0..5) = Pos 1..5
    pub role_filter: Option<usize>,
    /// Filter only locally starred comfort heroes
    pub comfort_only: bool,
}

impl Default for DraftState {
    fn default() -> Self {
        Self {
            mode: DraftMode::AllPick,
            sync_source: SyncSource::Waiting,
            my_side: None,
            first_pick_side: Side::Radiant,
            spectator_perspective: None,
            radiant_picks: [None; 5],
            dire_picks: [None; 5],
            radiant_bans: [None; 7],
            dire_bans: [None; 7],
            extra_bans: Vec::new(),
            gsi_turn: None,
            role_filter: None,
            comfort_only: false,
        }
    }
}

impl DraftState {
    pub fn radiant_pick_ids(&self) -> Vec<u16> {
        self.radiant_picks.iter().flatten().copied().collect()
    }

    pub fn dire_pick_ids(&self) -> Vec<u16> {
        self.dire_picks.iter().flatten().copied().collect()
    }

    pub fn radiant_ban_ids(&self) -> Vec<u16> {
        self.radiant_bans.iter().flatten().copied().collect()
    }

    pub fn dire_ban_ids(&self) -> Vec<u16> {
        self.dire_bans.iter().flatten().copied().collect()
    }

    pub fn total_picks_and_bans(&self) -> usize {
        self.radiant_picks.iter().flatten().count()
            + self.dire_picks.iter().flatten().count()
            + self.radiant_bans.iter().flatten().count()
            + self.dire_bans.iter().flatten().count()
    }

    /// Current active turn: driven directly by Valve GSI when present,
    /// otherwise inferred from Valve's 24-step CM sequence when in Captain's Mode.
    pub fn current_turn(&self) -> Option<ActiveTurn> {
        if let Some(turn) = self.gsi_turn {
            return Some(turn);
        }
        if self.mode == DraftMode::CaptainsMode {
            let done = self.total_picks_and_bans();
            if done < CM_SEQUENCE_24.len() {
                let s = CM_SEQUENCE_24[done];
                let side = if s.is_first_pick {
                    self.first_pick_side
                } else {
                    self.first_pick_side.opposite()
                };
                return Some(ActiveTurn {
                    side,
                    action: s.action,
                    step_num: Some(s.step),
                    time_remaining: None,
                });
            }
        }
        None
    }

    /// Which side's recommendations to compute:
    /// - Explicit spectator perspective override if set
    /// - In Spectator / CM with no `my_side`: active turn side
    /// - In Player mode: `my_side`
    /// - Default: Radiant
    pub fn perspective_side(&self) -> Side {
        if let Some(p) = self.spectator_perspective {
            return p;
        }
        if let Some(my) = self.my_side {
            return my;
        }
        if let Some(turn) = self.current_turn() {
            return turn.side;
        }
        Side::Radiant
    }

    /// Active recommendation action (Ban vs Pick).
    pub fn active_action(&self) -> DraftAction {
        match self.current_turn() {
            Some(turn) if self.mode == DraftMode::CaptainsMode => turn.action,
            Some(turn) if self.gsi_turn.is_some() => turn.action,
            _ => DraftAction::Pick,
        }
    }

    pub fn picks_for(&self, side: Side) -> Vec<u16> {
        match side {
            Side::Radiant => self.radiant_pick_ids(),
            Side::Dire => self.dire_pick_ids(),
        }
    }

    pub fn ally_ids(&self) -> Vec<u16> {
        self.picks_for(self.perspective_side())
    }

    pub fn enemy_ids(&self) -> Vec<u16> {
        self.picks_for(self.perspective_side().opposite())
    }

    /// Strictly excludes ALL picked heroes AND ALL banned heroes (CM + AP).
    pub fn unavailable_set(&self) -> HashSet<u16> {
        let mut s = HashSet::new();
        for id in self.radiant_picks.iter().flatten() {
            s.insert(*id);
        }
        for id in self.dire_picks.iter().flatten() {
            s.insert(*id);
        }
        for id in self.radiant_bans.iter().flatten() {
            s.insert(*id);
        }
        for id in self.dire_bans.iter().flatten() {
            s.insert(*id);
        }
        for &id in &self.extra_bans {
            s.insert(id);
        }
        s
    }

    pub fn set_slot(&mut self, target: SlotTarget, hero_id: Option<u16>) {
        // Prevent duplicate hero across any pick or ban slot
        if let Some(hid) = hero_id {
            for slot in &mut self.radiant_picks {
                if *slot == Some(hid) {
                    *slot = None;
                }
            }
            for slot in &mut self.dire_picks {
                if *slot == Some(hid) {
                    *slot = None;
                }
            }
            for slot in &mut self.radiant_bans {
                if *slot == Some(hid) {
                    *slot = None;
                }
            }
            for slot in &mut self.dire_bans {
                if *slot == Some(hid) {
                    *slot = None;
                }
            }
            self.extra_bans.retain(|&x| x != hid);
        }
        match target {
            SlotTarget::RadiantPick(i) if i < 5 => self.radiant_picks[i] = hero_id,
            SlotTarget::DirePick(i) if i < 5 => self.dire_picks[i] = hero_id,
            SlotTarget::RadiantBan(i) if i < 7 => self.radiant_bans[i] = hero_id,
            SlotTarget::DireBan(i) if i < 7 => self.dire_bans[i] = hero_id,
            _ => {}
        }
    }

    /// Add an All Pick banned hero into the first free ban slot (alternating Radiant/Dire ban strips for visual balance).
    pub fn add_ap_ban(&mut self, hero_id: u16) {
        if self.unavailable_set().contains(&hero_id) {
            return;
        }
        let rad_cnt = self.radiant_bans.iter().flatten().count();
        let dire_cnt = self.dire_bans.iter().flatten().count();
        if rad_cnt <= dire_cnt {
            if let Some(i) = self.radiant_bans.iter().position(|x| x.is_none()) {
                self.radiant_bans[i] = Some(hero_id);
                return;
            }
        }
        if let Some(i) = self.dire_bans.iter().position(|x| x.is_none()) {
            self.dire_bans[i] = Some(hero_id);
            return;
        }
        if let Some(i) = self.radiant_bans.iter().position(|x| x.is_none()) {
            self.radiant_bans[i] = Some(hero_id);
            return;
        }
        self.extra_bans.push(hero_id);
    }

    pub fn clear(&mut self) {
        self.radiant_picks = [None; 5];
        self.dire_picks = [None; 5];
        self.radiant_bans = [None; 7];
        self.dire_bans = [None; 7];
        self.extra_bans.clear();
        self.gsi_turn = None;
        self.spectator_perspective = None;
    }
}

/// Layered surface transparency preset for DirectComposition premultiplied rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OpacityPreset {
    /// Standard high-contrast surface (~96% background).
    #[default]
    Standard,
    /// Light translucent glass surface (~78% background).
    LightGlass,
    /// Translucent overlay surface (~62% background).
    Translucent,
}

/// Premultiplied layered alpha profile separating window backdrop/cards from crisp foreground text & icons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceAlphaProfile {
    pub bg_alpha: f32,
    pub card_alpha: f32,
    pub well_alpha: f32,
    pub border_alpha: f32,
    pub foreground_alpha: f32,
}

impl OpacityPreset {
    pub const ALL: [OpacityPreset; 3] = [
        OpacityPreset::Standard,
        OpacityPreset::LightGlass,
        OpacityPreset::Translucent,
    ];

    pub fn next(self) -> Self {
        match self {
            OpacityPreset::Standard => OpacityPreset::LightGlass,
            OpacityPreset::LightGlass => OpacityPreset::Translucent,
            OpacityPreset::Translucent => OpacityPreset::Standard,
        }
    }

    pub fn zh_label(self) -> &'static str {
        self.label(Language::ZhCn)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            OpacityPreset::Standard => tr(lang, UiKey::OpacityStandard),
            OpacityPreset::LightGlass => tr(lang, UiKey::OpacityLightGlass),
            OpacityPreset::Translucent => tr(lang, UiKey::OpacityTranslucent),
        }
    }

    /// Compute layered DirectComposition alpha values:
    /// - Click-through mode softens backdrop to ~60-62% and cards to ~68-72% while keeping text/icons 96-100% sharp.
    /// - Normal interactive mode honors the selected preset.
    pub fn surface_alphas(self, click_through: bool) -> SurfaceAlphaProfile {
        if click_through {
            return match self {
                OpacityPreset::Standard => SurfaceAlphaProfile {
                    bg_alpha: 0.62,
                    card_alpha: 0.72,
                    well_alpha: 0.76,
                    border_alpha: 0.90,
                    foreground_alpha: 0.98,
                },
                OpacityPreset::LightGlass => SurfaceAlphaProfile {
                    bg_alpha: 0.62,
                    card_alpha: 0.70,
                    well_alpha: 0.74,
                    border_alpha: 0.88,
                    foreground_alpha: 0.98,
                },
                OpacityPreset::Translucent => SurfaceAlphaProfile {
                    bg_alpha: 0.60,
                    card_alpha: 0.68,
                    well_alpha: 0.72,
                    border_alpha: 0.86,
                    foreground_alpha: 0.96,
                },
            };
        }
        match self {
            OpacityPreset::Standard => SurfaceAlphaProfile {
                bg_alpha: 0.96,
                card_alpha: 0.98,
                well_alpha: 0.96,
                border_alpha: 1.0,
                foreground_alpha: 1.0,
            },
            OpacityPreset::LightGlass => SurfaceAlphaProfile {
                bg_alpha: 0.78,
                card_alpha: 0.84,
                well_alpha: 0.86,
                border_alpha: 0.95,
                foreground_alpha: 1.0,
            },
            OpacityPreset::Translucent => SurfaceAlphaProfile {
                bg_alpha: 0.62,
                card_alpha: 0.70,
                well_alpha: 0.74,
                border_alpha: 0.90,
                foreground_alpha: 0.98,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppMode {
    #[default]
    DraftBp,
    Midway,
}

impl AppMode {
    pub fn label(self, lang: Language) -> &'static str {
        match self {
            AppMode::DraftBp => tr(lang, UiKey::ModeBp),
            AppMode::Midway => tr(lang, UiKey::ModeMidway),
        }
    }

    pub fn zh(self) -> &'static str {
        self.label(Language::ZhCn)
    }
}

fn default_true() -> bool {
    true
}

/// Dual-mode switch (`Kit | Custom`) for each Mode 2 (Midway of Madness) section
/// (Equipment, Augments, Skill Route). Always defaults to `Kit` for backward compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MidwaySectionMode {
    #[default]
    Kit,
    Custom,
}

impl MidwaySectionMode {
    #[inline]
    pub const fn is_kit(self) -> bool {
        matches!(self, MidwaySectionMode::Kit)
    }

    #[inline]
    pub const fn is_kit_ref(&self) -> bool {
        matches!(self, MidwaySectionMode::Kit)
    }

    #[inline]
    pub const fn is_custom(self) -> bool {
        matches!(self, MidwaySectionMode::Custom)
    }
}

/// Cross-match per-bucket (`"hero_npc|arch_id"`) preferences for Mode 2 (Midway of Madness):
/// - `selected_kit_idx`: active 6-item kit driving smart shop recommendations in `Kit` mode (`None` => kit `#1` / `0`).
/// - `items_mode` / `augments_mode` / `skill_mode`: independent `Kit | Custom` dual-mode switches (default `Kit`).
/// - `pinned_extra_items` / `pinned_extra_augments`: user-selected custom targets (driving pure custom highlighting
///   when the corresponding section is in `Custom` mode).
/// - `skill_prio`: optional custom Q/W/E/R skill-up priority order (used in `Custom` skill mode).
///
/// Legacy `"items"` and `"augments"` keys are transparently read via serde aliases; legacy `"souvenirs"` /
/// `"augments_customized"` keys are silently ignored on read and pruned on save.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MidwayArchPrefs {
    /// Active 6-item kit index (`None` defaults to kit `#1`, index `0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_kit_idx: Option<usize>,
    /// Equipment section mode (`Kit` = smart ordering/keep_gold/reroll, `Custom` = pure target highlights).
    #[serde(default, skip_serializing_if = "MidwaySectionMode::is_kit_ref")]
    pub items_mode: MidwaySectionMode,
    /// Augment section mode (`Kit` = smart part-avoidance + souvenir augs + weight-aware socket hints, `Custom` = pure pins).
    #[serde(default, skip_serializing_if = "MidwaySectionMode::is_kit_ref")]
    pub augments_mode: MidwaySectionMode,
    /// Skill route section mode (`Kit` = baked archetype `skill_order`, `Custom` = manual Q/W/E/R `skill_prio`).
    #[serde(default, skip_serializing_if = "MidwaySectionMode::is_kit_ref")]
    pub skill_mode: MidwaySectionMode,
    /// User-pinned items (custom build targets in `Custom` mode, or extra reminders).
    #[serde(default, alias = "items", skip_serializing_if = "Vec::is_empty")]
    pub pinned_extra_items: Vec<String>,
    /// User-pinned augment affix IDs or `"skill:<skill_target_id>"`.
    #[serde(default, alias = "augments", skip_serializing_if = "Vec::is_empty")]
    pub pinned_extra_augments: Vec<String>,
    /// Custom skill-up priority order (e.g. `["R", "W", "Q", "E"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skill_prio: Vec<String>,
}

impl MidwayArchPrefs {
    pub fn is_empty(&self) -> bool {
        self.selected_kit_idx.is_none()
            && self.items_mode.is_kit()
            && self.augments_mode.is_kit()
            && self.skill_mode.is_kit()
            && self.pinned_extra_items.is_empty()
            && self.pinned_extra_augments.is_empty()
            && self.skill_prio.is_empty()
    }
}

/// Cross-match favorites for Mode 2 (Midway of Madness).
/// Legacy `starred_heroes`, `starred_archetypes`, and `global_souvenirs` keys in old
/// `prefs.json` are silently ignored on read (no `deny_unknown_fields`) and pruned on save.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct MidwayPrefs {
    /// Per-bucket (`"hero_npc|arch_id"`) favorites for equipment, augments, and skill priority.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub buckets: std::collections::BTreeMap<String, MidwayArchPrefs>,
}

impl MidwayPrefs {
    pub fn is_empty(&self) -> bool {
        self.buckets.values().all(MidwayArchPrefs::is_empty)
    }

    pub fn prune_empty_buckets(&mut self) {
        self.buckets.retain(|_, v| !v.is_empty());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserPrefs {
    pub comfort_heroes: HashSet<u16>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub pinned_topmost: bool,
    pub collapsed: bool,
    pub hotkey: String,
    /// Transient in-match click-through state (never persisted across restarts; legacy `"click_through": true`
    /// is accepted on read and normalized to `false` so cold launch can never start locked).
    #[serde(default, skip_serializing)]
    pub click_through: bool,
    #[serde(default)]
    pub opacity_preset: OpacityPreset,
    /// Legacy per-(hero, archetype) Star lists; migrated losslessly into `midway_prefs.buckets[k].items` on load.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub midway_stars: std::collections::BTreeMap<String, Vec<String>>,
    /// Equal 5-dimension cross-match favorites for Mode 2 (Midway of Madness).
    #[serde(default, skip_serializing_if = "MidwayPrefs::is_empty")]
    pub midway_prefs: MidwayPrefs,
    /// Legacy R1..=R10 early transition filler toggle kept for silent backward compatibility.
    #[serde(default = "default_true")]
    pub midway_early_fill: bool,
    /// Auto-collapse to the 184×32 minimal strip when entering genuine combat (default: true).
    #[serde(default = "default_true")]
    pub combat_auto_collapse: bool,
    /// UI language preference (`"auto"` = follow OS UI language on fresh install, or explicit `"zh-CN"` / `"en-US"` / ...).
    #[serde(default)]
    pub language: LanguagePref,
}

impl UserPrefs {
    pub fn resolved_language(&self) -> Language {
        self.language.resolve()
    }

    pub const fn resolved_language_with(&self, system_lang: Language) -> Language {
        self.language.resolve_with(system_lang)
    }

    /// Losslessly merge legacy `midway_stars` into `midway_prefs.buckets[k].items` and clear `midway_stars`.
    pub fn migrate_legacy_midway_stars(&mut self) {
        if self.midway_stars.is_empty() {
            return;
        }
        let legacy = std::mem::take(&mut self.midway_stars);
        for (bucket_key, items) in legacy {
            if items.is_empty() {
                continue;
            }
            let entry = self.midway_prefs.buckets.entry(bucket_key).or_default();
            for item_id in items {
                if !entry.pinned_extra_items.iter().any(|x| x == &item_id) {
                    entry.pinned_extra_items.push(item_id);
                }
            }
        }
        self.midway_prefs.prune_empty_buckets();
    }

    /// Parse `prefs.json` bytes and run lossless legacy migrations.
    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let mut prefs: Self = serde_json::from_slice(bytes)?;
        prefs.click_through = false;
        prefs.migrate_legacy_midway_stars();
        Ok(prefs)
    }
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            comfort_heroes: HashSet::new(),
            window_x: None,
            window_y: None,
            pinned_topmost: true,
            collapsed: false,
            hotkey: "Alt+B".to_string(),
            click_through: false,
            opacity_preset: OpacityPreset::Standard,
            midway_stars: std::collections::BTreeMap::new(),
            midway_prefs: MidwayPrefs::default(),
            midway_early_fill: true,
            combat_auto_collapse: true,
            language: LanguagePref::Auto,
        }
    }
}

/// Unified app data directory name under `%LOCALAPPDATA%` (Windows) or `$HOME/.local/share`.
pub const APP_DATA_DIR_NAME: &str = "DBT";
/// Legacy app data directory names migrated losslessly in newest-first order.
pub const LEGACY_DATA_DIR_NAMES: [&str; 2] = ["Fulcrum", "DotaBP"];

fn copy_file_if_missing_atomic(src: &std::path::Path, dst: &std::path::Path) {
    if !src.is_file() || dst.exists() {
        return;
    }
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = dst.with_extension("migrate.tmp");
    if std::fs::copy(src, &tmp).is_ok() {
        if std::fs::rename(&tmp, dst).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Resolve `%LOCALAPPDATA%\DBT` under `base` and non-destructively migrate legacy
/// `Fulcrum` / `DotaBP` `prefs.json`, `meta_matrix.json`, and `models/` files when missing.
/// Never overwrites existing files in `DBT/` and keeps legacy directories intact as fallback backup.
pub fn resolve_and_migrate_data_dir(base: &std::path::Path) -> std::path::PathBuf {
    let dir = base.join(APP_DATA_DIR_NAME);
    let _ = std::fs::create_dir_all(&dir);

    for legacy_name in LEGACY_DATA_DIR_NAMES {
        let legacy = base.join(legacy_name);
        if !legacy.is_dir() {
            continue;
        }
        for fname in ["prefs.json", "meta_matrix.json"] {
            copy_file_if_missing_atomic(&legacy.join(fname), &dir.join(fname));
        }
        let legacy_models = legacy.join("models");
        if legacy_models.is_dir() {
            let dst_models = dir.join("models");
            for mfile in crate::core::midway::models_sync::ALLOWED_MODEL_FILES {
                copy_file_if_missing_atomic(&legacy_models.join(mfile), &dst_models.join(mfile));
            }
        }
    }

    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cm_sequence_matches_valve_734_24_steps() {
        assert_eq!(CM_SEQUENCE_24.len(), 24);
        let first_bans = CM_SEQUENCE_24
            .iter()
            .filter(|s| s.is_first_pick && s.action == DraftAction::Ban)
            .count();
        let second_bans = CM_SEQUENCE_24
            .iter()
            .filter(|s| !s.is_first_pick && s.action == DraftAction::Ban)
            .count();
        let first_picks = CM_SEQUENCE_24
            .iter()
            .filter(|s| s.is_first_pick && s.action == DraftAction::Pick)
            .count();
        let second_picks = CM_SEQUENCE_24
            .iter()
            .filter(|s| !s.is_first_pick && s.action == DraftAction::Pick)
            .count();
        assert_eq!(first_bans, 7);
        assert_eq!(second_bans, 7);
        assert_eq!(first_picks, 5);
        assert_eq!(second_picks, 5);
        // Phase 1 bans: 7 steps (F-S-S-F-S-S-F)
        assert_eq!(
            CM_SEQUENCE_24[0..7]
                .iter()
                .map(|s| (s.is_first_pick, s.action))
                .collect::<Vec<_>>(),
            vec![
                (true, DraftAction::Ban),
                (false, DraftAction::Ban),
                (false, DraftAction::Ban),
                (true, DraftAction::Ban),
                (false, DraftAction::Ban),
                (false, DraftAction::Ban),
                (true, DraftAction::Ban),
            ]
        );
    }

    #[test]
    fn legacy_prefs_json_with_old_rpg_fields_deserializes_cleanly() {
        let legacy = r#"{
            "comfort_heroes": [11, 29],
            "window_x": 100,
            "window_y": 200,
            "pinned_topmost": true,
            "collapsed": false,
            "hotkey": "Alt+B",
            "app_mode": "RpgGuide",
            "rpg_unlocked_heroes": [1, 2],
            "rpg_difficulty_tier": 5,
            "rpg_rescan_hotkey": "Alt+R",
            "click_through_hotkey": "Ctrl+F9"
        }"#;
        let prefs: UserPrefs = serde_json::from_str(legacy).expect("legacy prefs should parse");
        assert!(prefs.comfort_heroes.contains(&11));
        assert!(!prefs.click_through);
        assert_eq!(prefs.opacity_preset, OpacityPreset::Standard);
        assert_eq!(prefs.language, LanguagePref::Auto);

        let with_zh = r#"{
            "comfort_heroes": [],
            "window_x": null,
            "window_y": null,
            "pinned_topmost": true,
            "collapsed": false,
            "hotkey": "Alt+B",
            "language": "zh-CN"
        }"#;
        let parsed_zh: UserPrefs = serde_json::from_str(with_zh).expect("explicit zh-CN should parse");
        assert_eq!(parsed_zh.language, LanguagePref::Fixed(Language::ZhCn));
    }

    #[test]
    fn user_prefs_roundtrip_strips_transient_click_through_and_preserves_opacity() {
        let mut prefs = UserPrefs {
            click_through: true,
            opacity_preset: OpacityPreset::LightGlass,
            ..Default::default()
        };
        prefs.comfort_heroes.insert(123);

        let json = serde_json::to_string_pretty(&prefs).expect("serialize prefs");
        assert!(
            !json.contains("click_through"),
            "transient click_through must never be serialized to prefs.json: {json}"
        );
        let parsed: UserPrefs = serde_json::from_str(&json).expect("deserialize prefs");
        assert!(!parsed.click_through);
        assert_eq!(parsed.opacity_preset, OpacityPreset::LightGlass);
        assert!(parsed.comfort_heroes.contains(&123));

        // Legacy prefs.json carrying `"click_through": true` must load cleanly and normalize to false.
        let legacy = br#"{"comfort_heroes":[7],"window_x":100,"window_y":200,"pinned_topmost":true,"collapsed":false,"hotkey":"Alt+B","click_through":true,"opacity_preset":"Translucent"}"#;
        let normalized = UserPrefs::from_json_bytes(legacy).expect("legacy click_through=true must parse");
        assert!(!normalized.click_through, "cold-start click_through must always normalize to false");
        assert_eq!(normalized.opacity_preset, OpacityPreset::Translucent);
        let re_saved = serde_json::to_string(&normalized).expect("re-serialize normalized prefs");
        assert!(!re_saved.contains("click_through"));
    }

    #[test]
    fn surface_alpha_profile_keeps_foreground_crisp_and_softens_click_through() {
        for preset in OpacityPreset::ALL {
            let ct = preset.surface_alphas(true);
            assert!((0.59..=0.63).contains(&ct.bg_alpha), "click-through bg: {:?}", ct);
            assert!((0.67..=0.73).contains(&ct.card_alpha), "click-through card: {:?}", ct);
            assert!(ct.foreground_alpha >= 0.95, "foreground must stay crisp: {:?}", ct);

            let normal = preset.surface_alphas(false);
            assert!(normal.foreground_alpha >= 0.95);
        }
        assert!((OpacityPreset::Standard.surface_alphas(false).bg_alpha - 0.96).abs() < 0.01);
        assert!((OpacityPreset::LightGlass.surface_alphas(false).bg_alpha - 0.78).abs() < 0.01);
        assert!((OpacityPreset::Translucent.surface_alphas(false).bg_alpha - 0.62).abs() < 0.01);
    }

    #[test]
    fn load_with_embedded_baseline_preserves_bex_150_over_stale_or_refreshed_127_cache() {
        let embedded_bytes = include_bytes!("../../assets/meta_matrix.json");
        let mut stale: MetaMatrix =
            serde_json::from_slice(embedded_bytes).expect("embedded meta_matrix parses");
        stale.heroes.retain(|h| h.id != 150);
        assert_eq!(stale.heroes.len(), 127);

        // Case 1: Older cached v0.2.4 meta_matrix.json (127 heroes, older updated_at) -> falls back to embedded 128
        stale.updated_at = "2025-01-01T00:00:00Z".to_string();
        let stale_json = serde_json::to_vec(&stale).unwrap();
        let db1 = HeroDb::load_with_embedded_baseline(Some(&stale_json), embedded_bytes).unwrap();
        assert_eq!(db1.hero_id_by_npc("npc_dota_hero_bex"), Some(150));
        assert!(db1.matrix.heroes.len() >= 128);

        // Case 2: Newer OpenDota refresh lacking Valve-only hero 150 -> merges 150 back in!
        stale.updated_at = "2099-12-31T23:59:59Z".to_string();
        let newer_json = serde_json::to_vec(&stale).unwrap();
        let db2 = HeroDb::load_with_embedded_baseline(Some(&newer_json), embedded_bytes).unwrap();
        assert_eq!(db2.hero_id_by_npc("npc_dota_hero_bex"), Some(150));
        assert!(db2.matrix.heroes.len() >= 128);
    }

    #[test]
    fn v05_user_prefs_lossless_midway_stars_migration_and_5dim_roundtrip() {
        // Legacy prefs.json with `midway_stars` AND an obsolete `"transitions"` key inside a bucket
        let legacy_json = br#"{
            "comfort_heroes": [11],
            "window_x": 100,
            "window_y": 200,
            "pinned_topmost": true,
            "collapsed": false,
            "hotkey": "Alt+B",
            "midway_stars": {
                "npc_dota_hero_windrunner|windrunner_windrunner_focusfire_dc": [
                    "item_dc_ballista",
                    "item_greater_crit"
                ]
            },
            "midway_prefs": {
                "starred_heroes": ["npc_dota_hero_windrunner"],
                "starred_archetypes": {
                    "npc_dota_hero_windrunner": "windrunner_windrunner_focusfire_dc"
                },
                "global_souvenirs": ["refresher_shard"],
                "buckets": {
                    "npc_dota_hero_windrunner|windrunner_windrunner_focusfire_dc": {
                        "items": ["item_greater_crit", "item_satanic"],
                        "transitions": ["item_falcon_blade"],
                        "augments": ["skill:windrunner_focusfire", "item_extra_charge"],
                        "skill_prio": ["R", "W", "Q", "E"],
                        "souvenirs": ["anvil"]
                    }
                }
            }
        }"#;

        let prefs = UserPrefs::from_json_bytes(legacy_json)
            .expect("legacy prefs with midway_stars + ignored transitions must parse");
        assert!(
            prefs.midway_stars.is_empty(),
            "legacy midway_stars must be cleared after lossless merge"
        );
        let bucket = prefs
            .midway_prefs
            .buckets
            .get("npc_dota_hero_windrunner|windrunner_windrunner_focusfire_dc")
            .expect("migrated bucket must exist");
        // Merged without duplicates or loss
        assert_eq!(
            bucket.pinned_extra_items,
            vec!["item_greater_crit", "item_satanic", "item_dc_ballista"]
        );
        assert_eq!(
            bucket.pinned_extra_augments,
            vec!["skill:windrunner_focusfire", "item_extra_charge"]
        );
        assert_eq!(bucket.skill_prio, vec!["R", "W", "Q", "E"]);

        let saved = serde_json::to_vec(&prefs).expect("serialize migrated prefs");
        let reloaded = UserPrefs::from_json_bytes(&saved).expect("reload migrated prefs");
        assert_eq!(reloaded, prefs);
    }

    #[test]
    fn v05_rename_migrates_legacy_fulcrum_prefs_and_models_losslessly() {
        let root = std::env::temp_dir().join(format!(
            "dbt_legacy_migration_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let legacy_fulcrum = root.join("Fulcrum");
        let legacy_models = legacy_fulcrum.join("models");
        std::fs::create_dir_all(&legacy_models).unwrap();

        // Write legacy Fulcrum prefs with retained 3-dim stars + legacy meta_matrix + 4 model files
        let mut legacy_prefs = UserPrefs::default();
        legacy_prefs.midway_prefs.buckets.insert(
            "npc_dota_hero_mirana|mirana_phys_leap".to_string(),
            MidwayArchPrefs {
                selected_kit_idx: Some(1),
                items_mode: MidwaySectionMode::Kit,
                augments_mode: MidwaySectionMode::Kit,
                skill_mode: MidwaySectionMode::Kit,
                pinned_extra_items: vec!["item_dc_ballista".to_string()],
                pinned_extra_augments: vec!["skill:mirana_leap".to_string()],
                skill_prio: vec!["R".into(), "Q".into(), "E".into(), "W".into()],
            },
        );
        // Verify legacy JSON schema with `"items"`, `"augments"`, `"augments_customized"` deserializes cleanly
        let old_json = r#"{"items":["item_dc_ballista"],"augments":["skill:mirana_leap"],"augments_customized":true,"skill_prio":["R","Q","E","W"]}"#;
        let parsed_old: MidwayArchPrefs = serde_json::from_str(old_json).unwrap();
        assert_eq!(parsed_old.selected_kit_idx, None);
        assert_eq!(parsed_old.pinned_extra_items, vec!["item_dc_ballista"]);
        assert_eq!(parsed_old.pinned_extra_augments, vec!["skill:mirana_leap"]);
        std::fs::write(
            legacy_fulcrum.join("prefs.json"),
            serde_json::to_vec_pretty(&legacy_prefs).unwrap(),
        )
        .unwrap();
        std::fs::write(legacy_fulcrum.join("meta_matrix.json"), b"{\"cached\":1}").unwrap();
        for f in crate::core::midway::models_sync::ALLOWED_MODEL_FILES {
            std::fs::write(legacy_models.join(f), b"model-payload").unwrap();
        }

        // 1. First launch creates DBT/ and losslessly copies prefs, meta_matrix, and models
        let dbt_dir = resolve_and_migrate_data_dir(&root);
        assert_eq!(dbt_dir, root.join("DBT"));
        let migrated_bytes = std::fs::read(dbt_dir.join("prefs.json")).unwrap();
        let migrated_prefs = UserPrefs::from_json_bytes(&migrated_bytes).unwrap();
        assert_eq!(migrated_prefs, legacy_prefs);
        assert_eq!(
            std::fs::read(dbt_dir.join("meta_matrix.json")).unwrap(),
            b"{\"cached\":1}"
        );
        assert!(crate::core::midway::ocr_nn::has_all_models(
            &dbt_dir.join("models")
        ));

        // 2. Idempotency: updating DBT/prefs.json must NEVER be clobbered on subsequent launches
        let mut newer_prefs = migrated_prefs.clone();
        newer_prefs.comfort_heroes.insert(2);
        std::fs::write(
            dbt_dir.join("prefs.json"),
            serde_json::to_vec_pretty(&newer_prefs).unwrap(),
        )
        .unwrap();
        let _ = resolve_and_migrate_data_dir(&root);
        let after_bytes = std::fs::read(dbt_dir.join("prefs.json")).unwrap();
        let after_prefs = UserPrefs::from_json_bytes(&after_bytes).unwrap();
        assert_eq!(after_prefs, newer_prefs);

        let _ = std::fs::remove_dir_all(&root);
    }
}
