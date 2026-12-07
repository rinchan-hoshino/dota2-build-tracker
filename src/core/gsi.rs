use crate::core::model::{HeroDb, Side};
use serde_json::Value;

pub const GSI_PORT: u16 = 43895;
pub const GSI_CFG_FILENAME: &str = "gamestate_integration_dotabp.cfg";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePhase {
    Idle,
    HeroSelection,
    StrategyTime,
    InGame,
    PostGame,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GsiSnapshot {
    pub phase: GamePhase,
    pub my_side: Option<Side>,
    pub my_hero_id: Option<u16>,
    pub raw_state: String,
}

pub fn generate_gsi_cfg(port: u16) -> String {
    format!(
        r#""DotaBP Real-Time Draft Assistant"
{{
    "uri"           "http://127.0.0.1:{port}/gsi"
    "timeout"       "5.0"
    "buffer"        "0.1"
    "throttle"      "0.2"
    "heartbeat"     "15.0"
    "data"
    {{
        "provider"  "1"
        "map"       "1"
        "player"    "1"
        "hero"      "1"
        "draft"     "1"
    }}
}}
"#
    )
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

    let my_hero_id = v
        .pointer("/hero/id")
        .and_then(|n| n.as_u64())
        .filter(|&id| id > 0)
        .map(|id| id as u16)
        .or_else(|| {
            v.pointer("/hero/name")
                .and_then(|s| s.as_str())
                .and_then(|npc| db.hero_id_by_npc(npc))
        });

    Ok(GsiSnapshot {
        phase,
        my_side,
        my_hero_id,
        raw_state,
    })
}

/// Parse Steam `libraryfolders.vdf` to extract all library root paths (cross-platform pure parser).
pub fn parse_library_folders_vdf(content: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        // Match lines like: "path"    "D:\\games\\Steam"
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
    // Verify it appears in a LaunchOptions line near app 570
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

    #[test]
    fn parses_gsi_hero_selection_and_side() {
        let db = HeroDb::from_matrix(MetaMatrix {
            schema_version: 1,
            source: "t".into(),
            updated_at: "t".into(),
            heroes: vec![HeroData {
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
            }],
        });

        let payload = br#"{
            "map": { "game_state": "DOTA_GAMERULES_STATE_HERO_SELECTION" },
            "player": { "team_name": "radiant" },
            "hero": { "name": "npc_dota_hero_nevermore", "id": 11 }
        }"#;
        let snap = parse_gsi_payload(payload, &db).unwrap();
        assert_eq!(snap.phase, GamePhase::HeroSelection);
        assert_eq!(snap.my_side, Some(Side::Radiant));
        assert_eq!(snap.my_hero_id, Some(11));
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
}
