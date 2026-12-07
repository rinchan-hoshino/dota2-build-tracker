use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// 6-dimensional tactical composition vector labels:
/// 0: 先手硬控, 1: 前排承伤, 2: 推进折塔, 3: 团战爆发, 4: 物理持续/肉山, 5: 线优抗压
pub const DIM_NAMES: [&str; 6] = [
    "先手硬控",
    "前排承伤",
    "推进折塔",
    "团战爆发",
    "物理/肉山",
    "线优抗压",
];

pub const ROLE_NAMES: [&str; 5] = ["1号位", "2号位", "3号位", "4号位", "5号位"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaMatrix {
    pub schema_version: u32,
    pub source: String,
    pub updated_at: String,
    pub heroes: Vec<HeroData>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotTarget {
    Ally(usize),  // 0..5
    Enemy(usize), // 0..5
}

#[derive(Debug, Clone, Default)]
pub struct DraftState {
    pub my_side: Option<Side>,
    /// 5 ally hero slots (0..5)
    pub allies: [Option<u16>; 5],
    /// 5 enemy hero slots (0..5)
    pub enemies: [Option<u16>; 5],
    /// Banned hero IDs
    pub bans: Vec<u16>,
    /// Optional target role filter: None = Auto best open role, Some(0..5) = Pos 1..5
    pub role_filter: Option<usize>,
    /// Filter only locally starred comfort heroes
    pub comfort_only: bool,
}

impl DraftState {
    pub fn ally_ids(&self) -> Vec<u16> {
        self.allies.iter().flatten().copied().collect()
    }

    pub fn enemy_ids(&self) -> Vec<u16> {
        self.enemies.iter().flatten().copied().collect()
    }

    pub fn unavailable_set(&self) -> HashSet<u16> {
        let mut s = HashSet::new();
        for id in self.allies.iter().flatten() {
            s.insert(*id);
        }
        for id in self.enemies.iter().flatten() {
            s.insert(*id);
        }
        for &id in &self.bans {
            s.insert(id);
        }
        s
    }

    pub fn set_slot(&mut self, target: SlotTarget, hero_id: Option<u16>) {
        // Prevent duplicate hero across any slot
        if let Some(hid) = hero_id {
            for slot in &mut self.allies {
                if *slot == Some(hid) {
                    *slot = None;
                }
            }
            for slot in &mut self.enemies {
                if *slot == Some(hid) {
                    *slot = None;
                }
            }
        }
        match target {
            SlotTarget::Ally(i) if i < 5 => self.allies[i] = hero_id,
            SlotTarget::Enemy(i) if i < 5 => self.enemies[i] = hero_id,
            _ => {}
        }
    }

    pub fn clear(&mut self) {
        self.allies = [None; 5];
        self.enemies = [None; 5];
        self.bans.clear();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPrefs {
    pub comfort_heroes: HashSet<u16>,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub pinned_topmost: bool,
    pub collapsed: bool,
    pub hotkey: String,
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
        }
    }
}
