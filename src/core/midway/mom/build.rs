// Portions derived from Midway of Madness Plus — Copyright (c) 2026 Umid Sodikov (MIT License)
//! Minimal run context shared by `mom::advise` (reward & visitor advisors) and `mom_engine`.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Run snapshot forwarded into visitor/reward advisors.
#[derive(Debug, Clone, Default)]
pub struct Ctx {
    pub hero: String,
    /// 1 = Clown ... 5 = Puppet King, 6+ = Insanity
    pub diff: i32,
    /// Next combat round, 1 to 14
    pub round: i32,
    pub bag: Vec<String>,
    pub gold: i32,
    pub factor: f64,
    /// Items on offer or pinned now
    pub offered: HashSet<String>,
    /// Limited offers that can be paid now
    pub deals: HashMap<String, i32>,
    pub team: Vec<String>,
    pub mate_items: Vec<String>,
    /// Collecting new antiques / souvenirs
    pub coll: HashSet<String>,
    pub scepter: bool,
    pub shard: bool,
    /// Permanent Aghanim's Scepter ownership (excludes Rubick's temporary 3-round Tome buff).
    pub perm_scepter: bool,
    /// Permanent Aghanim's Shard ownership (excludes Rubick's temporary 3-round Scroll buff).
    pub perm_shard: bool,
    pub souvs: Vec<String>,
    pub augs: Vec<OwnAug>,
    pub cap: usize,
    /// Remaining team lives (`None` -> unknown)
    pub lives: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnAug {
    pub id: String,
    pub tier: usize,
    pub on: Option<String>,
}
