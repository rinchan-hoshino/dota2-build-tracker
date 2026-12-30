use crate::core::model::{
    ActiveTurn, DraftAction, DraftMode, DraftState, HeroDb, Side, SlotTarget, SyncSource,
};
use serde_json::Value;

pub const GSI_PORT: u16 = 43895;
pub const GSI_CFG_FILENAME: &str = "gamestate_integration_dbt.cfg";
/// Legacy GSI config filenames removed automatically so Dota 2 never double-POSTs to `127.0.0.1:43895`.
pub const LEGACY_GSI_CFG_FILENAMES: [&str; 2] = [
    "gamestate_integration_fulcrum.cfg",
    "gamestate_integration_dotabp.cfg",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePhase {
    Idle,
    HeroSelection,
    StrategyTime,
    InGame,
    PostGame,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GsiDraftBlock {
    pub active_team: Option<Side>,
    pub is_pick: Option<bool>,
    pub active_team_time_remaining: Option<u32>,
    pub radiant_bonus_time: Option<u32>,
    pub dire_bonus_time: Option<u32>,
    pub radiant_picks: [Option<u16>; 5],
    pub radiant_bans: [Option<u16>; 7],
    pub dire_picks: [Option<u16>; 5],
    pub dire_bans: [Option<u16>; 7],
}

impl GsiDraftBlock {
    pub fn has_any_entries(&self) -> bool {
        self.active_team.is_some()
            || self.is_pick.is_some()
            || self.radiant_picks.iter().any(|x| x.is_some())
            || self.dire_picks.iter().any(|x| x.is_some())
            || self.radiant_bans.iter().any(|x| x.is_some())
            || self.dire_bans.iter().any(|x| x.is_some())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GsiSnapshot {
    pub phase: GamePhase,
    pub my_side: Option<Side>,
    pub my_hero_id: Option<u16>,
    /// Raw Valve NPC hero name (e.g. `npc_dota_hero_sniper`), used by Mode 2 (Midway).
    pub my_hero_npc: Option<String>,
    /// `map.customgamename` (contains `dark_carnival` when playing Midway of Madness).
    pub custom_game_name: Option<String>,
    pub match_id: Option<String>,
    /// Player's current total gold (`player.gold`).
    pub gold: Option<i32>,
    /// Owned items across main 6 slots, 3 backpack slots, and 6 stash slots.
    pub items: Vec<String>,
    pub has_shard: bool,
    pub has_scepter: bool,
    pub is_spectator: bool,
    pub draft: Option<GsiDraftBlock>,
    /// Spectator `hero.team2` / `hero.team3` fallback picks (during strategy / in-game)
    pub spectator_radiant_heroes: [Option<u16>; 5],
    pub spectator_dire_heroes: [Option<u16>; 5],
    /// Parsed `mom::game::Game` view (abilities, level, souvenirs, clock, etc.) for Mode 2 pure-GSI skill-up hints.
    pub mom_game: crate::core::midway::mom::game::Game,
    pub raw_state: String,
}

impl GsiSnapshot {
    /// Golden auto-switch signal for Mode 2 (Midway of Madness / Dark Carnival Act II).
    pub fn is_dark_carnival(&self) -> bool {
        self.custom_game_name
            .as_deref()
            .is_some_and(|n| n.to_ascii_lowercase().contains("dark_carnival"))
    }

    /// True strictly during active match gameplay (`DOTA_GAMERULES_STATE_GAME_IN_PROGRESS`),
    /// excluding Hero Selection, Strategy Time, and Pre-Game.
    pub fn is_game_in_progress(&self) -> bool {
        self.raw_state == "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS"
    }
}

pub fn generate_gsi_cfg(port: u16) -> String {
    format!(
        r#""Dota 2 Build Tracker (DBT)"
{{
    "uri"           "http://127.0.0.1:{port}/gsi"
    "timeout"       "5.0"
    "buffer"        "0.05"
    "throttle"      "0.1"
    "heartbeat"     "15.0"
    "data"
    {{
        "provider"  "1"
        "map"       "1"
        "player"    "1"
        "hero"      "1"
        "draft"     "1"
        "items"     "1"
        "abilities" "1"
    }}
}}
"#
    )
}

fn parse_hero_from_team_obj(
    team_obj: &Value,
    prefix: &str,
    idx: usize,
    db: &HeroDb,
) -> Option<u16> {
    let id_key = format!("{prefix}{idx}_id");
    if let Some(id) = team_obj.get(&id_key).and_then(|v| v.as_u64()) {
        if id > 0 {
            return Some(id as u16);
        }
    }
    let class_key = format!("{prefix}{idx}_class");
    if let Some(cls) = team_obj.get(&class_key).and_then(|v| v.as_str()) {
        if !cls.is_empty() {
            return db.hero_id_by_npc(cls);
        }
    }
    None
}

fn parse_spectator_hero_team(team_obj: Option<&Value>, db: &HeroDb) -> [Option<u16>; 5] {
    let mut out = [None; 5];
    let Some(obj) = team_obj.and_then(|v| v.as_object()) else {
        return out;
    };
    // Keys are "player0".."player4" (Radiant) or "player5".."player9" (Dire)
    let mut entries: Vec<(&String, &Value)> = obj.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    for (slot_idx, (_, hval)) in entries.into_iter().take(5).enumerate() {
        let hid = hval
            .get("id")
            .and_then(|v| v.as_u64())
            .filter(|&id| id > 0)
            .map(|id| id as u16)
            .or_else(|| {
                hval.get("name")
                    .and_then(|s| s.as_str())
                    .and_then(|npc| db.hero_id_by_npc(npc))
            });
        out[slot_idx] = hid;
    }
    out
}

pub fn parse_gsi_payload(json_bytes: &[u8], db: &HeroDb) -> Result<GsiSnapshot, String> {
    let v: Value =
        serde_json::from_slice(json_bytes).map_err(|e| format!("Invalid GSI JSON: {e}"))?;

    let raw_state = v
        .pointer("/map/game_state")
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();

    let phase = match raw_state.as_str() {
        "DOTA_GAMERULES_STATE_HERO_SELECTION" => GamePhase::HeroSelection,
        "DOTA_GAMERULES_STATE_STRATEGY_TIME" | "DOTA_GAMERULES_STATE_TEAM_SHOWCASE" => {
            GamePhase::StrategyTime
        }
        "DOTA_GAMERULES_STATE_PRE_GAME" | "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS" => {
            GamePhase::InGame
        }
        "DOTA_GAMERULES_STATE_POST_GAME" | "DOTA_GAMERULES_STATE_DISCONNECT" => {
            GamePhase::PostGame
        }
        _ => GamePhase::Idle,
    };

    let my_side = v
        .pointer("/player/team_name")
        .and_then(|s| s.as_str())
        .and_then(|t| match t.to_ascii_lowercase().as_str() {
            "radiant" => Some(Side::Radiant),
            "dire" => Some(Side::Dire),
            _ => None,
        });

    let my_hero_npc = v
        .pointer("/hero/name")
        .and_then(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase());

    let my_hero_id = v
        .pointer("/hero/id")
        .and_then(|n| n.as_u64())
        .filter(|&id| id > 0)
        .map(|id| id as u16)
        .or_else(|| my_hero_npc.as_deref().and_then(|npc| db.hero_id_by_npc(npc)));

    let custom_game_name = v
        .pointer("/map/customgamename")
        .and_then(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);

    let match_id = v
        .pointer("/map/matchid")
        .and_then(|x| {
            x.as_str()
                .map(String::from)
                .or_else(|| x.as_u64().map(|n| n.to_string()))
        })
        .filter(|s| !s.is_empty() && s != "0");

    let gold = v
        .pointer("/player/gold")
        .and_then(|n| n.as_i64())
        .map(|g| g as i32);

    let has_shard = v
        .pointer("/hero/aghanims_shard")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let has_scepter = v
        .pointer("/hero/aghanims_scepter")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);

    let mut items = Vec::new();
    if let Some(item_obj) = v.get("items").and_then(|x| x.as_object()) {
        for slot_key in [
            "slot0", "slot1", "slot2", "slot3", "slot4", "slot5", "slot6", "slot7", "slot8",
            "backpack0", "backpack1", "backpack2", "stash0", "stash1", "stash2", "stash3",
            "stash4", "stash5",
        ] {
            if let Some(name) = item_obj
                .get(slot_key)
                .and_then(|s| s.get("name"))
                .and_then(|n| n.as_str())
            {
                if !name.is_empty() && name != "empty" {
                    items.push(name.to_string());
                }
            }
        }
    }

    // Full Valve GSI `draft` block (spectator / DotaTV / coach / tournament lobbies)
    let draft = v.get("draft").and_then(|d| {
        if !d.is_object() {
            return None;
        }
        let active_team = d.get("activeteam").and_then(|x| x.as_u64()).and_then(|t| match t {
            2 => Some(Side::Radiant),
            3 => Some(Side::Dire),
            _ => None,
        });
        let is_pick = d.get("pick").and_then(|x| x.as_bool());
        let active_team_time_remaining = d
            .get("activeteam_time_remaining")
            .and_then(|x| x.as_u64())
            .map(|t| t as u32);
        let radiant_bonus_time = d
            .get("radiant_bonus_time")
            .and_then(|x| x.as_u64())
            .map(|t| t as u32);
        let dire_bonus_time = d
            .get("dire_bonus_time")
            .and_then(|x| x.as_u64())
            .map(|t| t as u32);

        let mut radiant_picks = [None; 5];
        let mut radiant_bans = [None; 7];
        if let Some(t2) = d.get("team2") {
            for (i, slot) in radiant_picks.iter_mut().enumerate() {
                *slot = parse_hero_from_team_obj(t2, "pick", i, db);
            }
            for (i, slot) in radiant_bans.iter_mut().enumerate() {
                *slot = parse_hero_from_team_obj(t2, "ban", i, db);
            }
        }

        let mut dire_picks = [None; 5];
        let mut dire_bans = [None; 7];
        if let Some(t3) = d.get("team3") {
            for (i, slot) in dire_picks.iter_mut().enumerate() {
                *slot = parse_hero_from_team_obj(t3, "pick", i, db);
            }
            for (i, slot) in dire_bans.iter_mut().enumerate() {
                *slot = parse_hero_from_team_obj(t3, "ban", i, db);
            }
        }

        let blk = GsiDraftBlock {
            active_team,
            is_pick,
            active_team_time_remaining,
            radiant_bonus_time,
            dire_bonus_time,
            radiant_picks,
            radiant_bans,
            dire_picks,
            dire_bans,
        };
        if blk.has_any_entries() {
            Some(blk)
        } else {
            None
        }
    });

    // Spectator `hero.team2` / `hero.team3` blocks
    let spectator_radiant_heroes = parse_spectator_hero_team(v.pointer("/hero/team2"), db);
    let spectator_dire_heroes = parse_spectator_hero_team(v.pointer("/hero/team3"), db);

    let is_spectator = draft.is_some()
        || v.pointer("/hero/team2").is_some()
        || v.pointer("/hero/team3").is_some()
        || v.pointer("/player/team2").is_some()
        || v.pointer("/player/team3").is_some();

    let mom_game = crate::core::midway::mom::game::parse(&v);

    Ok(GsiSnapshot {
        phase,
        my_side,
        my_hero_id,
        my_hero_npc,
        custom_game_name,
        match_id,
        gold,
        items,
        has_shard,
        has_scepter,
        is_spectator,
        draft,
        spectator_radiant_heroes,
        spectator_dire_heroes,
        mom_game,
        raw_state,
    })
}

/// Apply a parsed Valve GSI snapshot directly onto `DraftState` and return the active `SyncSource`.
pub fn apply_gsi_snapshot(draft: &mut DraftState, snap: &GsiSnapshot) -> SyncSource {
    if let Some(ref gsi_draft) = snap.draft {
        draft.mode = DraftMode::CaptainsMode;
        draft.my_side = None; // Spectator / tournament full auto-read
        draft.radiant_picks = gsi_draft.radiant_picks;
        draft.dire_picks = gsi_draft.dire_picks;
        draft.radiant_bans = gsi_draft.radiant_bans;
        draft.dire_bans = gsi_draft.dire_bans;

        let done = draft.total_picks_and_bans();
        let step_num = if done < 24 {
            Some((done + 1) as u8)
        } else {
            Some(24)
        };
        draft.gsi_turn = match (gsi_draft.active_team, gsi_draft.is_pick) {
            (Some(side), Some(is_pick)) => Some(ActiveTurn {
                side,
                action: if is_pick {
                    DraftAction::Pick
                } else {
                    DraftAction::Ban
                },
                step_num,
                time_remaining: gsi_draft.active_team_time_remaining,
            }),
            _ => None,
        };
        draft.sync_source = SyncSource::GsiSpectator;
        return SyncSource::GsiSpectator;
    }

    if snap.is_spectator {
        let mut any = false;
        for i in 0..5 {
            if let Some(hid) = snap.spectator_radiant_heroes[i] {
                draft.set_slot(SlotTarget::RadiantPick(i), Some(hid));
                any = true;
            }
            if let Some(hid) = snap.spectator_dire_heroes[i] {
                draft.set_slot(SlotTarget::DirePick(i), Some(hid));
                any = true;
            }
        }
        if any {
            draft.my_side = None;
            draft.sync_source = SyncSource::GsiSpectator;
            return SyncSource::GsiSpectator;
        }
    }

    // Own-match player GSI (Valve masks `draft` block in own matchmaking games)
    if let Some(side) = snap.my_side {
        draft.my_side = Some(side);
    }
    if let Some(hid) = snap.my_hero_id {
        let side = draft.my_side.unwrap_or(Side::Radiant);
        let picks = match side {
            Side::Radiant => &draft.radiant_picks,
            Side::Dire => &draft.dire_picks,
        };
        if !picks.contains(&Some(hid)) {
            if let Some(empty_idx) = picks.iter().position(|x| x.is_none()) {
                let target = match side {
                    Side::Radiant => SlotTarget::RadiantPick(empty_idx),
                    Side::Dire => SlotTarget::DirePick(empty_idx),
                };
                draft.set_slot(target, Some(hid));
            }
        }
    }

    if matches!(snap.phase, GamePhase::HeroSelection | GamePhase::StrategyTime) {
        // Keep VisionAuto if vision already syncing picks, otherwise GsiPlayer
        if draft.sync_source != SyncSource::VisionAuto {
            draft.sync_source = SyncSource::GsiPlayer;
        }
    } else if snap.phase == GamePhase::Idle {
        draft.sync_source = SyncSource::Waiting;
    }
    draft.sync_source
}

/// Parse Steam `libraryfolders.vdf` to extract all library root paths (cross-platform pure parser).
pub fn parse_library_folders_vdf(content: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        let mut tokens = Vec::new();
        let mut in_quote = false;
        let mut cur = String::new();
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '"' {
                if in_quote {
                    tokens.push(std::mem::take(&mut cur));
                    in_quote = false;
                } else {
                    in_quote = true;
                }
            } else if in_quote {
                if c == '\\' && chars.peek() == Some(&'\\') {
                    chars.next();
                    cur.push('\\');
                } else {
                    cur.push(c);
                }
            }
        }
        for pair in tokens.windows(2) {
            if pair[0].eq_ignore_ascii_case("path") && !pair[1].is_empty() {
                paths.push(pair[1].clone());
            }
        }
    }
    paths
}

/// Read-only check whether user's Steam `localconfig.vdf` contains `-gamestateintegration` for Dota 2 (AppID 570).
pub fn has_gsi_launch_option(localconfig_content: &str) -> bool {
    let lower = localconfig_content.to_ascii_lowercase();
    if !lower.contains("-gamestateintegration") {
        return false;
    }
    if let Some(idx_570) = lower.find("\"570\"") {
        let window = &lower[idx_570..(idx_570 + 4096).min(lower.len())];
        if window.contains("-gamestateintegration") {
            return true;
        }
    }
    lower.contains("-gamestateintegration")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{HeroData, MetaMatrix};

    fn test_db() -> HeroDb {
        HeroDb::from_matrix(MetaMatrix {
            schema_version: 1,
            source: "t".into(),
            updated_at: "t".into(),
            heroes: vec![
                HeroData {
                    id: 1,
                    npc: "npc_dota_hero_antimage".into(),
                    en: "Anti-Mage".into(),
                    zh: "敌法师".into(),
                    aliases: vec![],
                    roles_w: [1.0, 0.0, 0.0, 0.0, 0.0],
                    dims: [0.2; 6],
                    winrate: 0.5,
                    picks: 100,
                    matchups: vec![],
                },
                HeroData {
                    id: 11,
                    npc: "npc_dota_hero_nevermore".into(),
                    en: "Shadow Fiend".into(),
                    zh: "影魔".into(),
                    aliases: vec![],
                    roles_w: [0.5, 1.0, 0.0, 0.0, 0.0],
                    dims: [0.2; 6],
                    winrate: 0.5,
                    picks: 100,
                    matchups: vec![],
                },
                HeroData {
                    id: 13,
                    npc: "npc_dota_hero_puck".into(),
                    en: "Puck".into(),
                    zh: "帕克".into(),
                    aliases: vec![],
                    roles_w: [0.0, 1.0, 0.2, 0.0, 0.0],
                    dims: [0.6; 6],
                    winrate: 0.52,
                    picks: 100,
                    matchups: vec![],
                },
                HeroData {
                    id: 97,
                    npc: "npc_dota_hero_magnataur".into(),
                    en: "Magnus".into(),
                    zh: "马格纳斯".into(),
                    aliases: vec![],
                    roles_w: [0.0, 0.3, 1.0, 0.2, 0.0],
                    dims: [0.7; 6],
                    winrate: 0.51,
                    picks: 100,
                    matchups: vec![],
                },
            ],
        })
    }

    #[test]
    fn parses_full_valve_gsi_spectator_draft_block() {
        let db = test_db();
        let payload = br#"{
            "map": { "game_state": "DOTA_GAMERULES_STATE_HERO_SELECTION" },
            "draft": {
                "activeteam": 3,
                "pick": false,
                "activeteam_time_remaining": 24,
                "radiant_bonus_time": 110,
                "dire_bonus_time": 95,
                "team2": {
                    "pick0_id": 11,
                    "pick0_class": "nevermore",
                    "pick1_id": 97,
                    "ban0_id": 1,
                    "ban1_class": "puck"
                },
                "team3": {
                    "pick0_class": "antimage",
                    "ban0_id": 13,
                    "ban1_id": 0
                }
            }
        }"#;
        let snap = parse_gsi_payload(payload, &db).unwrap();
        assert_eq!(snap.phase, GamePhase::HeroSelection);
        assert!(snap.is_spectator);
        let d = snap.draft.as_ref().expect("draft block should parse");
        assert_eq!(d.active_team, Some(Side::Dire));
        assert_eq!(d.is_pick, Some(false));
        assert_eq!(d.active_team_time_remaining, Some(24));
        assert_eq!(d.radiant_picks[0], Some(11));
        assert_eq!(d.radiant_picks[1], Some(97));
        assert_eq!(d.radiant_bans[0], Some(1));
        assert_eq!(d.radiant_bans[1], Some(13)); // resolved via ban1_class = "puck"
        assert_eq!(d.dire_picks[0], Some(1)); // resolved via pick0_class = "antimage"
        assert_eq!(d.dire_bans[0], Some(13));
        assert_eq!(d.dire_bans[1], None); // id 0 ignored

        let mut state = DraftState::default();
        let src = apply_gsi_snapshot(&mut state, &snap);
        assert_eq!(src, SyncSource::GsiSpectator);
        assert_eq!(state.mode, DraftMode::CaptainsMode);
        assert_eq!(state.active_action(), DraftAction::Ban);
        assert_eq!(state.perspective_side(), Side::Dire);
        assert_eq!(state.current_turn().unwrap().time_remaining, Some(24));
    }

    #[test]
    fn parses_gsi_player_hero_selection_and_cfg_blocks() {
        let db = test_db();
        let cfg = generate_gsi_cfg(GSI_PORT);
        assert!(cfg.contains("\"draft\""));
        assert!(cfg.contains("\"hero\""));
        assert!(cfg.contains("\"player\""));
        assert!(cfg.contains("\"map\""));

        let payload = br#"{
            "map": { "game_state": "DOTA_GAMERULES_STATE_HERO_SELECTION" },
            "player": { "team_name": "radiant" },
            "hero": { "name": "npc_dota_hero_nevermore", "id": 11 }
        }"#;
        let snap = parse_gsi_payload(payload, &db).unwrap();
        assert_eq!(snap.phase, GamePhase::HeroSelection);
        assert_eq!(snap.my_side, Some(Side::Radiant));
        assert_eq!(snap.my_hero_id, Some(11));
        assert!(!snap.is_spectator);

        let mut state = DraftState::default();
        let src = apply_gsi_snapshot(&mut state, &snap);
        assert_eq!(src, SyncSource::GsiPlayer);
        assert_eq!(state.radiant_picks[0], Some(11));
    }

    #[test]
    fn parses_steam_library_vdf_and_launch_opt() {
        let vdf = r#"
        "libraryfolders"
        {
            "0" { "path" "C:\\Program Files (x86)\\Steam" }
            "1" { "path" "D:\\games\\Steam" }
        }
        "#;
        let paths = parse_library_folders_vdf(vdf);
        assert_eq!(paths, vec!["C:\\Program Files (x86)\\Steam", "D:\\games\\Steam"]);

        let cfg = r#""570" { "LaunchOptions" "-novid -gamestateintegration" }"#;
        assert!(has_gsi_launch_option(cfg));
        assert!(!has_gsi_launch_option(r#""570" { "LaunchOptions" "-novid" }"#));
    }

    #[test]
    fn parses_slot6_to_slot8_backpack_and_stash_for_craft_detection() {
        let db = test_db();
        let payload = br#"{
            "map": { "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS", "customgamename": "dark_carnival" },
            "hero": { "name": "npc_dota_hero_hoodwink", "id": 123, "aghanims_shard": false },
            "player": { "gold": 982 },
            "items": {
                "slot0": { "name": "item_power_treads" },
                "slot1": { "name": "item_dc_ballista" },
                "slot2": { "name": "item_desolator" },
                "slot3": { "name": "item_greater_crit" },
                "slot4": { "name": "item_dragon_lance" },
                "slot5": { "name": "item_hyperstone" },
                "slot6": { "name": "item_mithril_hammer" },
                "slot7": { "name": "empty" },
                "slot8": { "name": "empty" },
                "stash0": { "name": "item_gloves" }
            }
        }"#;
        let snap = parse_gsi_payload(payload, &db).unwrap();
        assert_eq!(snap.items.len(), 8, "must read all 8 items across slot0..8 + stash0..5, got {:?}", snap.items);
        assert!(snap.items.contains(&"item_mithril_hammer".to_string()), "slot6 backpack mithril hammer must be read");
        assert!(snap.items.contains(&"item_gloves".to_string()), "stash0 gloves must be read");
    }
}
