use crate::core::model::{DraftState, HeroData, HeroDb, DIM_NAMES};
use std::collections::HashSet;

/// Empirical Bayes shrinkage constant κ = 150 games.
pub const KAPPA: f64 = 150.0;

/// Six-dimension tactical saturation parameters (λ_k, τ_k):
/// [先手硬控, 前排承伤, 推进折塔, 团战爆发, 物理持续/肉山, 线优抗压]
const COMP_LAMBDA: [f64; 6] = [0.22, 0.20, 0.14, 0.16, 0.16, 0.12];
const COMP_TAU: [f64; 6] = [0.75, 0.80, 0.85, 0.90, 0.85, 1.00];

#[derive(Debug, Clone)]
pub struct Recommendation {
    pub hero_id: u16,
    pub zh: String,
    pub en: String,
    pub best_role: usize, // 0..5 => Pos 1..5
    pub win_prob: f64,    // σ(z) in 0..1
    pub delta_pct: f64,   // Net winrate gain vs 50% baseline (percentage points)
    pub z_score: f64,
    pub reasons: Vec<String>, // Top 3 explanation badges
    pub is_comfort: bool,
}

#[derive(Debug, Clone)]
pub struct ThreatWarning {
    pub hero_id: u16,
    pub zh: String,
    pub threat_pct: f64,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct DraftReport {
    pub recommendations: Vec<Recommendation>,
    pub enemy_threats: Vec<ThreatWarning>,
    pub team_dims: [f32; 6],
    pub baseline_win_prob: f64,
}

#[inline]
pub fn logit(p: f64) -> f64 {
    let p = p.clamp(0.01, 0.99);
    (p / (1.0 - p)).ln()
}

#[inline]
pub fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// Orthogonal counter residual S_cnt(h, e):
/// S_cnt(h, e) = (n / (n + κ)) * [logit(w_{h vs e}) - (logit(w_h) - logit(w_e))]
/// Strictly strips hero h and enemy e base winrates to prevent double counting.
pub fn counter_residual(db: &HeroDb, h: &HeroData, e: &HeroData) -> f64 {
    let Some((games, wins)) = db.matchup(h.id, e.id) else {
        return 0.0;
    };
    if games == 0 {
        return 0.0;
    }
    let n = games as f64;
    let w_he = (wins as f64 + 0.5) / (n + 1.0);
    let expected = logit(h.winrate as f64) - logit(e.winrate as f64);
    let shrink = n / (n + KAPPA);
    shrink * (logit(w_he) - expected)
}

/// Orthogonal synergy residual S_syn(h, a):
/// Uses complementary tactical vector coupling + lane/role harmony when direct pair table
/// is not provided by OpenDota free endpoint, bounded strictly in log-odds space and zero-centered.
pub fn synergy_residual(h: &HeroData, a: &HeroData) -> f64 {
    // Complementary tactical pairs:
    // (0: init_stun <-> 3: teamfight_burst), (1: frontline <-> 4: phys_rosh), (2: push <-> 5: lane_pressure)
    let init_burst = (h.dims[0] as f64) * (a.dims[3] as f64) + (h.dims[3] as f64) * (a.dims[0] as f64);
    let front_carry = (h.dims[1] as f64) * (a.dims[4] as f64) + (h.dims[4] as f64) * (a.dims[1] as f64);
    let push_lane = (h.dims[2] as f64) * (a.dims[5] as f64) + (h.dims[5] as f64) * (a.dims[2] as f64);

    // Penalize severe role overlap (two pure pos-1 carries fighting for farm)
    let mut role_overlap = 0.0f64;
    for r in 0..5 {
        role_overlap += (h.roles_w[r] as f64) * (a.roles_w[r] as f64);
    }
    let raw = 0.10 * (init_burst - 0.65) + 0.09 * (front_carry - 0.60) + 0.06 * (push_lane - 0.70)
        - 0.08 * (role_overlap - 0.55).max(0.0);
    raw.clamp(-0.22, 0.26)
}

/// Concave saturation composition potential Φ(C) = Σ_k λ_k ln(1 + C_k / τ_k).
pub fn comp_potential(dims_sum: &[f64; 6]) -> f64 {
    let mut total = 0.0;
    for k in 0..6 {
        total += COMP_LAMBDA[k] * (1.0 + dims_sum[k].max(0.0) / COMP_TAU[k]).ln();
    }
    total
}

/// Marginal composition gain ΔΦ_comp(A, h, r) = Φ(C_A + d_h) - Φ(C_A) - baseline_avg_gain.
pub fn comp_marginal_gain(ally_dims: &[f64; 6], h: &HeroData) -> (f64, usize, f64) {
    let mut after = *ally_dims;
    let mut best_dim = 0usize;
    let mut best_dim_gain = -1.0f64;
    let mut total_gain = 0.0f64;

    for k in 0..6 {
        let before_k = COMP_LAMBDA[k] * (1.0 + ally_dims[k].max(0.0) / COMP_TAU[k]).ln();
        after[k] += h.dims[k] as f64;
        let after_k = COMP_LAMBDA[k] * (1.0 + after[k].max(0.0) / COMP_TAU[k]).ln();
        let dk = after_k - before_k;
        total_gain += dk;
        if dk > best_dim_gain {
            best_dim_gain = dk;
            best_dim = k;
        }
    }
    // Center around a typical hero's marginal gain (~0.24 when team is small, decays with team size)
    let expected_baseline = {
        let mut avg = [0.0f64; 6];
        for k in 0..6 {
            avg[k] = ally_dims[k] + 0.55;
        }
        comp_potential(&avg) - comp_potential(ally_dims)
    };
    (total_gain - expected_baseline, best_dim, best_dim_gain)
}

/// Estimate which roles (0..5) are still open in the ally draft.
fn open_roles(db: &HeroDb, allies: &[u16]) -> [f64; 5] {
    let mut covered = [0.0f64; 5];
    for &aid in allies {
        if let Some(h) = db.hero(aid) {
            // Find ally's primary role
            let mut best_r = 0;
            let mut best_w = -1.0f32;
            for (r, &w) in h.roles_w.iter().enumerate() {
                if w > best_w {
                    best_w = w;
                    best_r = r;
                }
            }
            covered[best_r] = (covered[best_r] + 1.0).min(1.0);
        }
    }
    let mut open = [1.0f64; 5];
    for r in 0..5 {
        open[r] = (1.0 - covered[r]).max(0.15);
    }
    open
}

/// Compute Δ_meta(h, r): base high-MMR log-odds + role fit adjustment.
fn meta_role_score(h: &HeroData, role: usize, role_open_weight: f64) -> f64 {
    let base = logit(h.winrate as f64);
    let fit = h.roles_w[role] as f64;
    // Penalize off-role picks sharply so pos-5 filter doesn't recommend Anti-Mage
    let role_penalty = if fit >= 0.45 {
        (fit - 0.5) * 0.14
    } else {
        -0.85 * (0.45 - fit)
    };
    base + role_penalty + (role_open_weight - 0.5) * 0.08
}

pub fn recommend(
    db: &HeroDb,
    draft: &DraftState,
    comfort: &HashSet<u16>,
    top_n: usize,
) -> DraftReport {
    let allies = draft.ally_ids();
    let enemies = draft.enemy_ids();
    let unavailable = draft.unavailable_set();

    let mut ally_dims = [0.0f64; 6];
    for &aid in &allies {
        if let Some(h) = db.hero(aid) {
            for k in 0..6 {
                ally_dims[k] += h.dims[k] as f64;
            }
        }
    }
    let open_w = open_roles(db, &allies);
    let norm_a = ((allies.len() + 1) as f64).sqrt();
    let norm_e = ((enemies.len() + 1) as f64).sqrt();

    let mut recs: Vec<Recommendation> = Vec::new();

    for h in &db.matrix.heroes {
        if unavailable.contains(&h.id) {
            continue;
        }
        let is_comfort = comfort.contains(&h.id);
        if draft.comfort_only && !is_comfort {
            continue;
        }

        // Determine target role r in 0..5
        let best_role = match draft.role_filter {
            Some(r) if r < 5 => {
                if h.roles_w[r] < 0.15 {
                    continue; // Strictly hide unplayable off-role heroes when user explicitly picked a position
                }
                r
            }
            _ => {
                let mut br = 0usize;
                let mut bs = f64::NEG_INFINITY;
                for r in 0..5 {
                    let s = (h.roles_w[r] as f64) * open_w[r];
                    if s > bs {
                        bs = s;
                        br = r;
                    }
                }
                br
            }
        };

        let delta_meta = meta_role_score(h, best_role, open_w[best_role]);

        // Synergy sum + top synergy reason
        let mut syn_sum = 0.0f64;
        let mut best_syn: Option<(f64, &str)> = None;
        for &aid in &allies {
            if let Some(a) = db.hero(aid) {
                let s = synergy_residual(h, a);
                syn_sum += s;
                if best_syn.map_or(true, |(v, _)| s > v) {
                    best_syn = Some((s, a.zh.as_str()));
                }
            }
        }
        let syn_term = syn_sum / norm_a;

        // Counter sum + top counter reasons
        let mut cnt_sum = 0.0f64;
        let mut cnt_items: Vec<(f64, &str)> = Vec::new();
        for &eid in &enemies {
            if let Some(e) = db.hero(eid) {
                let c = counter_residual(db, h, e);
                cnt_sum += c;
                cnt_items.push((c, e.zh.as_str()));
            }
        }
        cnt_items.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let cnt_term = cnt_sum / norm_e;

        // 6-dim concave composition marginal gain
        let (comp_term, best_dim_idx, best_dim_gain) = comp_marginal_gain(&ally_dims, h);

        let z = delta_meta + syn_term + cnt_term + comp_term;
        let win_prob = sigmoid(z);
        let delta_pct = (win_prob - 0.5) * 100.0;

        // Build top-3 concise explanation badges
        let mut reasons: Vec<String> = Vec::new();
        for (c, ename) in cnt_items.iter().take(2) {
            if *c > 0.04 {
                let pct = (sigmoid(*c) - 0.5) * 100.0;
                reasons.push(format!("克制{ename} +{pct:.1}%"));
            }
        }
        if best_dim_gain > 0.055 && ally_dims[best_dim_idx] < 1.3 {
            reasons.push(format!("补{}", DIM_NAMES[best_dim_idx]));
        }
        if let Some((s, aname)) = best_syn {
            if s > 0.04 && reasons.len() < 3 {
                let pct = (sigmoid(s) - 0.5) * 100.0;
                reasons.push(format!("搭{aname} +{pct:.1}%"));
            }
        }
        if reasons.is_empty() {
            let meta_pct = (h.winrate as f64 - 0.5) * 100.0;
            if meta_pct >= 0.5 {
                reasons.push(format!("版本强势 +{meta_pct:.1}%"));
            } else {
                reasons.push(format!("补{}", DIM_NAMES[best_dim_idx]));
            }
        }
        reasons.truncate(3);

        recs.push(Recommendation {
            hero_id: h.id,
            zh: h.zh.clone(),
            en: h.en.clone(),
            best_role,
            win_prob,
            delta_pct,
            z_score: z,
            reasons,
            is_comfort,
        });
    }

    recs.sort_by(|a, b| {
        b.z_score
            .partial_cmp(&a.z_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    recs.truncate(top_n);

    // Enemy threat / Ban warning: heroes that strongly counter our current allies
    let enemy_threats = compute_enemy_threats(db, &allies, &unavailable, 3);

    // Current draft baseline win probability (if both sides have picks)
    let mut base_z = 0.0f64;
    for &aid in &allies {
        if let Some(a) = db.hero(aid) {
            base_z += logit(a.winrate as f64) * 0.25;
            for &eid in &enemies {
                if let Some(e) = db.hero(eid) {
                    base_z += counter_residual(db, a, e) * 0.35;
                }
            }
        }
    }
    for &eid in &enemies {
        if let Some(e) = db.hero(eid) {
            base_z -= logit(e.winrate as f64) * 0.25;
        }
    }

    let mut team_dims_f32 = [0.0f32; 6];
    for k in 0..6 {
        team_dims_f32[k] = (ally_dims[k] as f32 / 2.5).clamp(0.0, 1.0);
    }

    DraftReport {
        recommendations: recs,
        enemy_threats,
        team_dims: team_dims_f32,
        baseline_win_prob: sigmoid(base_z),
    }
}

fn compute_enemy_threats(
    db: &HeroDb,
    allies: &[u16],
    unavailable: &HashSet<u16>,
    limit: usize,
) -> Vec<ThreatWarning> {
    if allies.is_empty() {
        return Vec::new();
    }
    let norm = ((allies.len() + 1) as f64).sqrt();
    let mut threats = Vec::new();

    for h in &db.matrix.heroes {
        if unavailable.contains(&h.id) {
            continue;
        }
        let mut score = logit(h.winrate as f64) * 0.45;
        let mut worst_ally: Option<(f64, &str)> = None;
        for &aid in allies {
            if let Some(a) = db.hero(aid) {
                let c = counter_residual(db, h, a);
                score += c / norm;
                if worst_ally.map_or(true, |(v, _)| c > v) {
                    worst_ally = Some((c, a.zh.as_str()));
                }
            }
        }
        if score > 0.08 {
            let threat_pct = (sigmoid(score) - 0.5) * 100.0;
            let reason = match worst_ally {
                Some((c, aname)) if c > 0.05 => format!("极克己方{aname}"),
                _ => "版本高危抢选".to_string(),
            };
            threats.push(ThreatWarning {
                hero_id: h.id,
                zh: h.zh.clone(),
                threat_pct,
                reason,
            });
        }
    }

    threats.sort_by(|a, b| {
        b.threat_pct
            .partial_cmp(&a.threat_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    threats.truncate(limit);
    threats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::MetaMatrix;

    fn mock_db() -> HeroDb {
        HeroDb::from_matrix(MetaMatrix {
            schema_version: 1,
            source: "test".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            heroes: vec![
                HeroData {
                    id: 1,
                    npc: "npc_dota_hero_antimage".into(),
                    en: "Anti-Mage".into(),
                    zh: "敌法师".into(),
                    aliases: vec!["am".into()],
                    roles_w: [1.0, 0.0, 0.0, 0.0, 0.0],
                    dims: [0.1, 0.2, 0.7, 0.4, 0.9, 0.3],
                    winrate: 0.50,
                    picks: 5000,
                    matchups: vec![[2, 500, 180]], // AM loses hard to Axe (36% WR)
                },
                HeroData {
                    id: 2,
                    npc: "npc_dota_hero_axe".into(),
                    en: "Axe".into(),
                    zh: "斧王".into(),
                    aliases: vec!["axe".into()],
                    roles_w: [0.0, 0.0, 1.0, 0.0, 0.0],
                    dims: [0.95, 0.95, 0.3, 0.7, 0.3, 0.8],
                    winrate: 0.52,
                    picks: 6000,
                    matchups: vec![[1, 500, 320]], // Axe beats AM 64%
                },
                HeroData {
                    id: 35,
                    npc: "npc_dota_hero_sniper".into(),
                    en: "Sniper".into(),
                    zh: "狙击手".into(),
                    aliases: vec!["sniper".into()],
                    roles_w: [0.7, 0.9, 0.0, 0.0, 0.0],
                    dims: [0.1, 0.1, 0.8, 0.6, 0.9, 0.8],
                    winrate: 0.52,
                    picks: 6000,
                    matchups: vec![[1, 500, 250]], // Neutral vs AM
                },
            ],
        })
    }

    #[test]
    fn orthogonal_counter_residual_strips_base_winrate() {
        let db = mock_db();
        let axe = db.hero(2).unwrap();
        let am = db.hero(1).unwrap();
        let sniper = db.hero(35).unwrap();

        // Axe (52%) vs AM (50%) with 64% matchup WR -> strong positive residual
        let r_axe_am = counter_residual(&db, axe, am);
        assert!(r_axe_am > 0.30, "expected strong counter residual, got {r_axe_am}");

        // Sniper (52%) vs AM (50%) with 50% matchup WR -> slightly negative residual because expected > 50%
        let r_sniper_am = counter_residual(&db, sniper, am);
        assert!(r_sniper_am < 0.0, "expected negative residual when underperforming base WR, got {r_sniper_am}");

        // Anti-symmetry check (up to Laplace 0.5 smoothing)
        let r_am_axe = counter_residual(&db, am, axe);
        assert!((r_axe_am + r_am_axe).abs() < 0.02);
    }

    #[test]
    fn concave_comp_gain_rewards_missing_frontline_and_stun() {
        let db = mock_db();
        let axe = db.hero(2).unwrap();
        let sniper = db.hero(35).unwrap();

        // Squishy greedy team: high phys_rosh & push, zero stun & zero frontline
        let greedy_team = [0.15, 0.20, 1.60, 1.10, 1.85, 1.30];
        let (gain_axe, best_dim_axe, _) = comp_marginal_gain(&greedy_team, axe);
        let (gain_sniper, _, _) = comp_marginal_gain(&greedy_team, sniper);

        assert!(
            gain_axe > gain_sniper + 0.08,
            "Axe should beat Sniper on greedy team: axe={gain_axe}, sniper={gain_sniper}"
        );
        assert!(best_dim_axe == 0 || best_dim_axe == 1);
    }

    #[test]
    fn recommends_axe_against_enemy_am_and_flags_threat() {
        let db = mock_db();
        let mut draft = DraftState::default();
        draft.enemies[0] = Some(1); // Enemy picked AM

        let report = recommend(&db, &draft, &HashSet::new(), 6);
        assert_eq!(report.recommendations[0].hero_id, 2);
        assert!(report.recommendations[0].reasons.iter().any(|r| r.contains("克制敌法师")));

        // Reverse: if ally picked AM, Axe should be flagged as top enemy threat
        let mut draft2 = DraftState::default();
        draft2.allies[0] = Some(1);
        let report2 = recommend(&db, &draft2, &HashSet::new(), 6);
        assert_eq!(report2.enemy_threats[0].hero_id, 2);
    }

    #[test]
    fn real_opendota_matrix_end_to_end() {
        let bytes = include_bytes!("../../assets/meta_matrix.json");
        let db = HeroDb::from_json(bytes).expect("meta_matrix.json should parse");
        assert!(db.matrix.heroes.len() >= 120, "expected >=120 real heroes");

        let mut draft = DraftState::default();
        draft.allies[0] = Some(11); // SF
        draft.allies[1] = Some(97); // Magnus
        draft.enemies[0] = Some(1); // AM
        draft.enemies[1] = Some(17); // Storm

        let report = recommend(&db, &draft, &HashSet::new(), 6);
        assert_eq!(report.recommendations.len(), 6);
        for rec in &report.recommendations {
            assert!(rec.win_prob > 0.05 && rec.win_prob < 0.95);
            assert!(!rec.reasons.is_empty());
        }
        assert!(!report.enemy_threats.is_empty());
    }
}
