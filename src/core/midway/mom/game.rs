// Portions derived from Midway of Madness Plus — Copyright (c) 2026 Umid Sodikov (MIT License)
//! What Dota itself reports (Game State Integration).
use super::data::HERO;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::OnceLock;

fn known_souvenir_slugs() -> &'static HashSet<String> {
    static SLUGS: OnceLock<HashSet<String>> = OnceLock::new();
    SLUGS.get_or_init(|| {
        let mut set = HashSet::new();
        if let Ok(Value::Array(arr)) =
            serde_json::from_str::<Value>(include_str!("../mom_data/souvenirs.json"))
        {
            for v in arr {
                if let Some(id) = v["id"].as_str() {
                    if let Some(slug) = id.strip_prefix("item_dark_carnival_relic_") {
                        set.insert(slug.to_string());
                    }
                }
            }
        }
        set
    })
}

/// Strictly parse a Valve GSI `permanent_buffs` modifier key into a canonical souvenir ID
/// (`item_dark_carnival_relic_<slug>`). Rejects derived aura/ally/effect/buff/debuff/shield/regen
/// modifiers and requires an exact `<slug>` match against `souvenirs.json`.
pub fn parse_souvenir_buff_id(name: &str) -> Option<String> {
    let trimmed = name.trim();
    let slug = trimmed
        .strip_prefix("modifier_item_dark_carnival_relic_")
        .or_else(|| trimmed.strip_prefix("modifier_dark_carnival_relic_"))
        .or_else(|| trimmed.strip_prefix("item_dark_carnival_relic_"))
        .or_else(|| trimmed.strip_prefix("dark_carnival_relic_"))?;
    const DERIVED_SUFFIXES: &[&str] = &[
        "_aura", "_effect", "_buff", "_debuff", "_ally", "_shield", "_regen",
    ];
    if DERIVED_SUFFIXES.iter().any(|suf| slug.ends_with(suf)) {
        return None;
    }
    if known_souvenir_slugs().contains(slug) {
        Some(format!("item_dark_carnival_relic_{slug}"))
    } else {
        None
    }
}

fn default_skill_active() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub level: i32,
    pub ult: bool,
    #[serde(default)]
    pub passive: bool,
    /// Valve GSI `ability_active` (defaults to `true` when omitted; `false` on hidden sub/shard/ungranted abilities)
    #[serde(default = "default_skill_active")]
    pub active: bool,
}

impl Default for Skill {
    fn default() -> Self {
        Self {
            name: String::new(),
            level: 0,
            ult: false,
            passive: false,
            active: true,
        }
    }
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Game { /// a game of the event is running
    pub event: bool, pub id: String, /// hero_selection, strategy_time, game_in_progress, post_game ...
    pub state: String, pub won: Option<bool>, pub paused: bool, pub clock: i32, pub hero: String, pub level: i32, pub gold: i32, pub alive: bool,
    /// everything carried or in the stash
    pub items: Vec<String>,
    /// Exact 9-slot mapping (`slot0..slot5` main inventory + `slot6..slot8` backpack),
    /// matching Dota 2's 3×3 socket-picker modal 1:1.
    #[serde(default)]
    pub item_slots: [Option<String>; 9],
    pub skills: Vec<Skill>, pub attr: i32,
    /// Valve GSI `hero.ability_points` (authoritative unspent skill points when present)
    #[serde(default)]
    pub ability_points: Option<i32>,
    pub scepter: bool, pub shard: bool, /// souvenir ids from the hero's buffs
    pub souvs: Vec<String>, pub me: String }

pub fn parse(v: &Value) -> Game {
    let st = v["map"]["game_state"].as_str().unwrap_or("").trim_start_matches("DOTA_GAMERULES_STATE_").to_lowercase(); let h = &v["hero"]; let p = &v["player"];
    let name = h["name"].as_str().filter(|n| n.starts_with(HERO) && n.len() > HERO.len()).unwrap_or("").to_string(); let i = |x: &Value| x.as_i64().unwrap_or(0) as i32;
    let win = v["map"]["win_team"].as_str().unwrap_or("none"); let team = p["team_name"].as_str().unwrap_or("radiant");
    let mut items = Vec::new();
    let mut item_slots: [Option<String>; 9] = Default::default();
    if let Some(o) = v["items"].as_object() {
        for (k, x) in o {
            if k.starts_with("slot") || k.starts_with("stash") {
                if let Some(n) = x["name"].as_str().filter(|n| n.starts_with("item_")) {
                    items.push(n.to_string());
                    if let Some(rest) = k.strip_prefix("slot") {
                        if let Ok(idx) = rest.parse::<usize>() {
                            if idx < 9 {
                                item_slots[idx] = Some(n.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    let mut skills = Vec::new();
    if let Some(o) = v["abilities"].as_object() { let mut k: Vec<_> = o.iter().filter(|(k, _)| k.starts_with("ability")).collect(); k.sort_by_key(|(k, _)| k[7..].parse::<i32>().unwrap_or(99));
        for (_, a) in k { let n = a["name"].as_str().unwrap_or(""); if n.is_empty() || n.contains("special_bonus") { continue; } let active = a["ability_active"] != false; skills.push(Skill { name: n.into(), level: i(&a["level"]), ult: a["ultimate"] == true, passive: a["passive"] == true, active }); } }
    let mut souvs = Vec::new();
    let mut buffs = |b: &Value| {
        let mut add = |n: &str| {
            if let Some(id) = parse_souvenir_buff_id(n) {
                if !souvs.contains(&id) {
                    souvs.push(id);
                }
            }
        };
        match b {
            Value::Object(o) => o.keys().for_each(|k| add(k)),
            Value::Array(a) => a
                .iter()
                .for_each(|x| add(x["name"].as_str().or(x.as_str()).unwrap_or(""))),
            _ => {}
        }
    };
    buffs(&h["permanent_buffs"]);
    let ability_points = h.get("ability_points").and_then(|x| x.as_i64()).map(|x| x as i32);
    Game { event: v["map"]["customgamename"].as_str().unwrap_or("").contains("dark_carnival"), id: v["map"]["matchid"].as_str().filter(|m| *m != "0").unwrap_or("").into(), won: if win == "none" || win.is_empty() { None } else { Some(win == team) },
        paused: v["map"]["paused"] == true, clock: i(&v["map"]["clock_time"]), hero: name, level: i(&h["level"]), gold: i(&p["gold"]), alive: h["alive"] != false, items, item_slots, skills, attr: i(&h["attributes_level"]), ability_points,
        scepter: h["aghanims_scepter"] == true, shard: h["aghanims_shard"] == true, souvs, me: p["name"].as_str().unwrap_or("").into(), state: st }
}
impl Game { pub fn live(&self) -> bool { self.event && !self.id.is_empty() && !self.hero.is_empty() && self.state == "game_in_progress" }
    pub fn picking(&self) -> bool { self.event && matches!(self.state.as_str(), "hero_selection" | "wait_for_players_to_load" | "strategy_time" | "custom_game_setup") } }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn v074_fix3_gsi_permanent_buffs_rejects_teammate_aura_and_derived_modifiers() {
        let payload = json!({
            "map": {
                "customgamename": "dark_carnival",
                "matchid": "123456",
                "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                "clock_time": 120
            },
            "hero": {
                "name": "npc_dota_hero_sniper",
                "level": 5,
                "alive": true,
                "permanent_buffs": {
                    "modifier_item_dark_carnival_relic_moon_glaive": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_aura": { "stack_count": 1 },
                    "modifier_item_dark_carnival_relic_deploy_turrets_effect": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_buff": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_debuff": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_ally": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_shield": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_regen": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_deploy_turrets_turret_extra": { "stack_count": 1 },
                    "modifier_dark_carnival_relic_unknown_fake_slug": { "stack_count": 1 }
                }
            },
            "player": {
                "gold": 500,
                "team_name": "radiant",
                "name": "Player"
            }
        });
        let g = parse(&payload);
        assert_eq!(
            g.souvs,
            vec!["item_dark_carnival_relic_moon_glaive".to_string()],
            "Only exact canonical souvenir slugs from souvenirs.json may be parsed from permanent_buffs"
        );
    }
}
