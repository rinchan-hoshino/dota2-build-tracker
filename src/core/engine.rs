use crate::core::i18n::{tr, Language, UiKey};
use crate::core::model::{dim_name, role_name, DraftAction, DraftState, HeroData, HeroDb, Side};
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
    pub win_prob: f64,    // σ(z) in 0..1 (for Ban: enemy threat win_prob if picked)
    pub delta_pct: f64,   // Net winrate/threat gain vs 50% baseline (percentage points)
    pub z_score: f64,
    pub reasons: Vec<String>, // Top 3 explanation badges
    pub is_comfort: bool,
    pub action: DraftAction,
}

#[derive(Debug, Clone)]
pub struct ThreatWarning {
    pub hero_id: u16,
    pub zh: String,
    pub threat_pct: f64,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct DraftBalance {
    /// Live Radiant draft win probability in 0..1
    pub radiant_win_prob: f64,
    /// Live Dire draft win probability in 0..1 (= 1 - radiant_win_prob)
    pub dire_win_prob: f64,
    /// Concise Chinese verdict for spectator / match bar
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct DraftReport {
    pub action_mode: DraftAction,
    pub perspective: Side,
    /// Active Top-N recommendations (Picks when Pick turn, Bans when Ban turn)
    pub recommendations: Vec<Recommendation>,
    /// Always-available Top-5 Smart Ban recommendations for the active perspective
    pub ban_recommendations: Vec<Recommendation>,
    /// Missing tactical/role capability badges for the active team
    pub role_gaps: Vec<String>,
    /// Radiant vs Dire live draft win-rate balance
    pub balance: DraftBalance,
    pub enemy_threats: Vec<ThreatWarning>,
    pub team_dims: [f32; 6],
    pub baseline_win_prob: f64,
}

#[inline]
pub fn logit(p: f64) -> f64 {
    if !p.is_finite() {
        return 0.0;
    }
    let p = p.clamp(0.01, 0.99);
    (p / (1.0 - p)).ln()
}

#[inline]
pub fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// Orthogonal counter residual S_cnt(h, e):
/// S_cnt(h, e) = (n / (n + κ)) * [logit(w_{h vs e}) - (logit(w_h) - logit(w_e))]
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
/// Complementary tactical vector coupling + lane/role harmony, bounded in log-odds space.
pub fn synergy_residual(h: &HeroData, a: &HeroData) -> f64 {
    let init_burst = (h.dims[0] as f64) * (a.dims[3] as f64) + (h.dims[3] as f64) * (a.dims[0] as f64);
    let front_carry = (h.dims[1] as f64) * (a.dims[4] as f64) + (h.dims[4] as f64) * (a.dims[1] as f64);
    let push_lane = (h.dims[2] as f64) * (a.dims[5] as f64) + (h.dims[5] as f64) * (a.dims[2] as f64);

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

/// Marginal composition gain ΔΦ_comp(A, h) = Φ(C_A + d_h) - Φ(C_A) - baseline_avg_gain.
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
    let expected_baseline = {
        let mut avg = [0.0f64; 6];
        for k in 0..6 {
            avg[k] = ally_dims[k] + 0.55;
        }
        comp_potential(&avg) - comp_potential(ally_dims)
    };
    (total_gain - expected_baseline, best_dim, best_dim_gain)
}

fn sum_team_dims(db: &HeroDb, team: &[u16]) -> [f64; 6] {
    let mut dims = [0.0f64; 6];
    for &hid in team {
        if let Some(h) = db.hero(hid) {
            for k in 0..6 {
                dims[k] += h.dims[k] as f64;
            }
        }
    }
    dims
}

/// Estimate which roles (0..5) are still open in a team draft.
fn open_roles(db: &HeroDb, team: &[u16]) -> [f64; 5] {
    let mut covered = [0.0f64; 5];
    for &aid in team {
        if let Some(h) = db.hero(aid) {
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

fn eb_meta_logit(h: &HeroData) -> f64 {
    let n = h.picks as f64;
    let shrink = n / (n + 300.0);
    logit(h.winrate as f64) * shrink
}

fn meta_role_score(h: &HeroData, role: usize, role_open_weight: f64) -> f64 {
    let base = eb_meta_logit(h);
    let fit = h.roles_w[role] as f64;
    let role_penalty = if fit >= 0.45 {
        (fit - 0.5) * 0.14
    } else {
        -0.85 * (0.45 - fit)
    };
    base + role_penalty + (role_open_weight - 0.5) * 0.08
}

/// Compute concise missing-capability badges (`缺少先手控制` / `Needs Initiation`).
fn compute_role_gaps(db: &HeroDb, allies: &[u16], ally_dims: &[f64; 6], lang: Language) -> Vec<String> {
    if allies.is_empty() {
        return Vec::new();
    }
    let mut gaps = Vec::new();
    let threshold = (allies.len() as f64 * 0.36).clamp(0.45, 1.35);
    let dim_labels = [
        (0, tr(lang, UiKey::DraftGapInitiation)),
        (1, tr(lang, UiKey::DraftGapFrontline)),
        (4, tr(lang, UiKey::DraftGapPhysical)),
        (3, tr(lang, UiKey::DraftGapBurst)),
        (2, tr(lang, UiKey::DraftGapPush)),
    ];
    let mut deficits: Vec<(f64, &str)> = dim_labels
        .iter()
        .filter_map(|&(idx, label)| {
            let def = threshold - ally_dims[idx];
            if def > 0.10 {
                Some((def, label))
            } else {
                None
            }
        })
        .collect();
    deficits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, label) in deficits.into_iter().take(2) {
        gaps.push(label.to_string());
    }

    // Check missing support (Pos 4/5) if 3+ picks already exist
    let open = open_roles(db, allies);
    if allies.len() >= 2 && open[3] > 0.8 && open[4] > 0.8 && gaps.len() < 3 {
        gaps.push(tr(lang, UiKey::DraftGapSupport).to_string());
    } else if allies.len() >= 2 && open[0] > 0.8 && gaps.len() < 3 {
        gaps.push(tr(lang, UiKey::DraftGapCore).to_string());
    }
    gaps.truncate(3);
    gaps
}

/// Compute Radiant vs Dire live draft win-rate balance.
pub fn compute_draft_balance(db: &HeroDb, radiant: &[u16], dire: &[u16]) -> DraftBalance {
    compute_draft_balance_i18n(db, radiant, dire, Language::ZhCn)
}

pub fn compute_draft_balance_i18n(
    db: &HeroDb,
    radiant: &[u16],
    dire: &[u16],
    lang: Language,
) -> DraftBalance {
    if radiant.is_empty() && dire.is_empty() {
        return DraftBalance {
            radiant_win_prob: 0.5,
            dire_win_prob: 0.5,
            summary: tr(lang, UiKey::DraftBalanceWaiting).to_string(),
        };
    }

    let mut z_meta = 0.0f64;
    let mut z_cnt = 0.0f64;
    let mut z_syn = 0.0f64;

    for &rid in radiant {
        if let Some(r) = db.hero(rid) {
            z_meta += eb_meta_logit(r) * 0.28;
            for &did in dire {
                if let Some(d) = db.hero(did) {
                    z_cnt += counter_residual(db, r, d) * 0.34;
                }
            }
        }
    }
    for &did in dire {
        if let Some(d) = db.hero(did) {
            z_meta -= eb_meta_logit(d) * 0.28;
        }
    }

    // Intra-team synergy difference
    for i in 0..radiant.len() {
        for j in (i + 1)..radiant.len() {
            if let (Some(a), Some(b)) = (db.hero(radiant[i]), db.hero(radiant[j])) {
                z_syn += synergy_residual(a, b) * 0.35;
            }
        }
    }
    for i in 0..dire.len() {
        for j in (i + 1)..dire.len() {
            if let (Some(a), Some(b)) = (db.hero(dire[i]), db.hero(dire[j])) {
                z_syn -= synergy_residual(a, b) * 0.35;
            }
        }
    }

    // Composition & role coverage completeness (scaled by min team size so uneven pick counts stay fair)
    let r_dims = sum_team_dims(db, radiant);
    let d_dims = sum_team_dims(db, dire);
    let z_comp = if radiant.len() == dire.len() && !radiant.is_empty() {
        let r_open = open_roles(db, radiant);
        let d_open = open_roles(db, dire);
        let r_cov: f64 = r_open.iter().map(|&w| 1.0 - w).sum();
        let d_cov: f64 = d_open.iter().map(|&w| 1.0 - w).sum();
        (comp_potential(&r_dims) - comp_potential(&d_dims)) * 0.55 + (r_cov - d_cov) * 0.08
    } else {
        0.0
    };

    let total_z = (z_meta + z_cnt + z_syn + z_comp).clamp(-1.6, 1.6);
    let rad_p = sigmoid(total_z);
    let dire_p = 1.0 - rad_p;

    let diff_pct = (rad_p - 0.5) * 100.0;
    let summary = if diff_pct.abs() < 1.2 {
        tr(lang, UiKey::DraftBalanceEven).to_string()
    } else if diff_pct > 0.0 {
        if z_cnt > z_comp && z_cnt > 0.06 {
            tr(lang, UiKey::DraftBalanceRadMatchups).to_string()
        } else if z_syn > 0.04 {
            tr(lang, UiKey::DraftBalanceRadSynergy).to_string()
        } else {
            tr(lang, UiKey::DraftBalanceRadOverall).to_string()
        }
    } else if -z_cnt > -z_comp && z_cnt < -0.06 {
        tr(lang, UiKey::DraftBalanceDireMatchups).to_string()
    } else if z_syn < -0.04 {
        tr(lang, UiKey::DraftBalanceDireSynergy).to_string()
    } else {
        tr(lang, UiKey::DraftBalanceDireOverall).to_string()
    };

    DraftBalance {
        radiant_win_prob: rad_p,
        dire_win_prob: dire_p,
        summary,
    }
}

/// Smart Ban Recommendations (`推荐禁用 Top N`):
/// Scores unpicked & unbanned heroes that (a) hardest-counter our already-picked lineup,
/// (b) strongly synergize with enemy's already-picked heroes + fill enemy's open roles,
/// weighted by high-MMR pick/win threat.
pub fn recommend_bans(
    db: &HeroDb,
    our_picks: &[u16],
    enemy_picks: &[u16],
    unavailable: &HashSet<u16>,
    top_n: usize,
) -> Vec<Recommendation> {
    recommend_bans_i18n(db, our_picks, enemy_picks, unavailable, top_n, Language::ZhCn)
}

pub fn recommend_bans_i18n(
    db: &HeroDb,
    our_picks: &[u16],
    enemy_picks: &[u16],
    unavailable: &HashSet<u16>,
    top_n: usize,
    lang: Language,
) -> Vec<Recommendation> {
    let enemy_dims = sum_team_dims(db, enemy_picks);
    let enemy_open = open_roles(db, enemy_picks);
    let norm_ours = ((our_picks.len() + 1) as f64).sqrt();
    let norm_enemy = ((enemy_picks.len() + 1) as f64).sqrt();

    let mut bans = Vec::new();
    for h in &db.matrix.heroes {
        if unavailable.contains(&h.id) {
            continue;
        }

        // Best open role this hero would fill for the ENEMY team
        let mut best_role = 0usize;
        let mut best_fit = f64::NEG_INFINITY;
        for r in 0..5 {
            let s = (h.roles_w[r] as f64) * enemy_open[r];
            if s > best_fit {
                best_fit = s;
                best_role = r;
            }
        }

        // (a) Counter threat against OUR already-picked heroes
        let mut cnt_sum = 0.0f64;
        let mut worst_ally: Vec<(f64, &str)> = Vec::new();
        for &aid in our_picks {
            if let Some(a) = db.hero(aid) {
                let c = counter_residual(db, h, a);
                cnt_sum += c;
                worst_ally.push((c, a.display_name(lang)));
            }
        }
        worst_ally.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let cnt_term = cnt_sum / norm_ours;

        // (b) Synergy with ENEMY's already-picked heroes + enemy composition/role gap
        let mut syn_sum = 0.0f64;
        let mut best_esyn: Option<(f64, &str)> = None;
        for &eid in enemy_picks {
            if let Some(e) = db.hero(eid) {
                let s = synergy_residual(h, e);
                syn_sum += s;
                if best_esyn.is_none_or(|(v, _)| s > v) {
                    best_esyn = Some((s, e.display_name(lang)));
                }
            }
        }
        let syn_term = syn_sum / norm_enemy;
        let (comp_term, _, _) = comp_marginal_gain(&enemy_dims, h);
        let role_fill = meta_role_score(h, best_role, enemy_open[best_role]) * 0.55;

        // Decision-theoretic Ban Expected Value:
        // BanEV(h) = P(EnemyPicks h | OpenRoles) * max(0, z_threat(h)) (+ negative floor if non-threat).
        let z_threat = cnt_term * 1.15 + syn_term * 0.85 + comp_term * 0.55 + role_fill;
        let p_pop = (h.picks as f64) / (h.picks as f64 + 8000.0);
        let role_match = best_fit.clamp(0.15, 1.0);
        let p_enemy_picks = (p_pop * (0.35 + 0.65 * role_match)).clamp(0.05, 1.0);
        let z = if z_threat > 0.0 {
            p_enemy_picks * z_threat * 1.45
        } else {
            z_threat
        };
        let threat_prob = sigmoid(z);
        let delta_pct = (threat_prob - 0.5) * 100.0;

        let mut reasons = Vec::new();
        for (c, aname) in worst_ally.iter().take(2) {
            if *c > 0.04 {
                let pct = (sigmoid(*c) - 0.5) * 100.0;
                reasons.push(format!(
                    "{} {aname} +{pct:.1}%",
                    tr(lang, UiKey::DraftReasonCounters)
                ));
            }
        }
        if let Some((s, ename)) = best_esyn {
            if s > 0.04 && reasons.len() < 3 {
                let pct = (sigmoid(s) - 0.5) * 100.0;
                reasons.push(format!(
                    "{} {ename} +{pct:.1}%",
                    tr(lang, UiKey::DraftReasonSynergy)
                ));
            }
        }
        if enemy_open[best_role] > 0.8 && h.roles_w[best_role] >= 0.65 && reasons.len() < 3 {
            let rname = role_name(best_role, lang);
            reasons.push(format!(
                "{} {rname}",
                tr(lang, UiKey::DraftReasonDenies)
            ));
        }
        if reasons.is_empty() {
            let meta_pct = (h.winrate as f64 - 0.5) * 100.0;
            let rname = role_name(best_role, lang);
            reasons.push(if meta_pct >= 0.5 {
                format!(
                    "{} +{meta_pct:.1}%",
                    tr(lang, UiKey::DraftReasonHighMetaWr)
                )
            } else {
                format!(
                    "{} {rname}",
                    tr(lang, UiKey::DraftReasonThreat)
                )
            });
        }
        reasons.truncate(3);

        bans.push(Recommendation {
            hero_id: h.id,
            zh: h.zh.clone(),
            en: h.en.clone(),
            best_role,
            win_prob: threat_prob,
            delta_pct,
            z_score: z,
            reasons,
            is_comfort: false,
            action: DraftAction::Ban,
        });
    }

    bans.sort_by(|a, b| {
        b.z_score
            .partial_cmp(&a.z_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    bans.truncate(top_n);
    bans
}

pub fn recommend(
    db: &HeroDb,
    draft: &DraftState,
    comfort: &HashSet<u16>,
    top_n: usize,
) -> DraftReport {
    recommend_i18n(db, draft, comfort, top_n, Language::ZhCn)
}

pub fn recommend_i18n(
    db: &HeroDb,
    draft: &DraftState,
    comfort: &HashSet<u16>,
    top_n: usize,
    lang: Language,
) -> DraftReport {
    let perspective = draft.perspective_side();
    let action_mode = draft.active_action();
    let allies = draft.picks_for(perspective);
    let enemies = draft.picks_for(perspective.opposite());
    let unavailable = draft.unavailable_set();

    let ally_dims = sum_team_dims(db, &allies);
    let open_w = open_roles(db, &allies);
    let norm_a = ((allies.len() + 1) as f64).sqrt();
    let norm_e = ((enemies.len() + 1) as f64).sqrt();

    let ban_recommendations =
        recommend_bans_i18n(db, &allies, &enemies, &unavailable, top_n.max(5), lang);
    let role_gaps = compute_role_gaps(db, &allies, &ally_dims, lang);
    let balance = compute_draft_balance_i18n(
        db,
        &draft.radiant_pick_ids(),
        &draft.dire_pick_ids(),
        lang,
    );

    let recommendations = if action_mode == DraftAction::Ban {
        ban_recommendations.iter().take(top_n).cloned().collect()
    } else {
        let mut recs: Vec<Recommendation> = Vec::new();
        for h in &db.matrix.heroes {
            if unavailable.contains(&h.id) {
                continue;
            }
            let is_comfort = comfort.contains(&h.id);
            if draft.comfort_only && !is_comfort {
                continue;
            }

            let best_role = match draft.role_filter {
                Some(r) if r < 5 => {
                    if h.roles_w[r] < 0.15 {
                        continue;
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

            let mut syn_sum = 0.0f64;
            let mut best_syn: Option<(f64, &str)> = None;
            for &aid in &allies {
                if let Some(a) = db.hero(aid) {
                    let s = synergy_residual(h, a);
                    syn_sum += s;
                    if best_syn.is_none_or(|(v, _)| s > v) {
                        best_syn = Some((s, a.display_name(lang)));
                    }
                }
            }
            let syn_term = syn_sum / norm_a;

            let mut cnt_sum = 0.0f64;
            let mut cnt_items: Vec<(f64, &str)> = Vec::new();
            for &eid in &enemies {
                if let Some(e) = db.hero(eid) {
                    let c = counter_residual(db, h, e);
                    cnt_sum += c;
                    cnt_items.push((c, e.display_name(lang)));
                }
            }
            cnt_items.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
            let cnt_term = cnt_sum / norm_e;

            let (comp_term, best_dim_idx, best_dim_gain) = comp_marginal_gain(&ally_dims, h);

            let z = delta_meta + syn_term + cnt_term + comp_term;
            let win_prob = sigmoid(z);
            let delta_pct = (win_prob - 0.5) * 100.0;

            let mut reasons: Vec<String> = Vec::new();
            for (c, ename) in cnt_items.iter().take(2) {
                if *c > 0.04 {
                    let pct = (sigmoid(*c) - 0.5) * 100.0;
                    reasons.push(format!(
                        "{} {ename} +{pct:.1}%",
                        tr(lang, UiKey::DraftReasonCounters)
                    ));
                }
            }
            if best_dim_gain > 0.055 && ally_dims[best_dim_idx] < 1.3 {
                reasons.push(dim_name(best_dim_idx, lang).to_string());
            }
            if let Some((s, aname)) = best_syn {
                if s > 0.04 && reasons.len() < 3 {
                    let pct = (sigmoid(s) - 0.5) * 100.0;
                    reasons.push(format!(
                        "{} {aname} +{pct:.1}%",
                        tr(lang, UiKey::DraftReasonSynergy)
                    ));
                }
            }
            if reasons.is_empty() {
                let meta_pct = (h.winrate as f64 - 0.5) * 100.0;
                if meta_pct >= 0.5 {
                    reasons.push(format!(
                        "{} +{meta_pct:.1}%",
                        tr(lang, UiKey::DraftReasonStrongMeta)
                    ));
                } else {
                    reasons.push(dim_name(best_dim_idx, lang).to_string());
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
                action: DraftAction::Pick,
            });
        }

        recs.sort_by(|a, b| {
            b.z_score
                .partial_cmp(&a.z_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        recs.truncate(top_n);
        recs
    };

    let enemy_threats: Vec<ThreatWarning> = ban_recommendations
        .iter()
        .take(3)
        .map(|b| ThreatWarning {
            hero_id: b.hero_id,
            zh: b.zh.clone(),
            threat_pct: b.delta_pct.max(0.0),
            reason: b.reasons.first().cloned().unwrap_or_default(),
        })
        .collect();

    let mut team_dims_f32 = [0.0f32; 6];
    for k in 0..6 {
        team_dims_f32[k] = (ally_dims[k] as f32 / 2.5).clamp(0.0, 1.0);
    }

    let baseline_win_prob = match perspective {
        Side::Radiant => balance.radiant_win_prob,
        Side::Dire => balance.dire_win_prob,
    };

    DraftReport {
        action_mode,
        perspective,
        recommendations,
        ban_recommendations,
        role_gaps,
        balance,
        enemy_threats,
        team_dims: team_dims_f32,
        baseline_win_prob,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{DraftMode, MetaMatrix, SlotTarget};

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
                    matchups: vec![[1, 500, 250]],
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

        let r_axe_am = counter_residual(&db, axe, am);
        assert!(r_axe_am > 0.30);
        let r_sniper_am = counter_residual(&db, sniper, am);
        assert!(r_sniper_am < 0.0);
        let r_am_axe = counter_residual(&db, am, axe);
        assert!((r_axe_am + r_am_axe).abs() < 0.02);
    }

    #[test]
    fn concave_comp_gain_rewards_missing_frontline_and_stun() {
        let db = mock_db();
        let axe = db.hero(2).unwrap();
        let sniper = db.hero(35).unwrap();

        let greedy_team = [0.15, 0.20, 1.60, 1.10, 1.85, 1.30];
        let (gain_axe, best_dim_axe, _) = comp_marginal_gain(&greedy_team, axe);
        let (gain_sniper, _, _) = comp_marginal_gain(&greedy_team, sniper);

        assert!(gain_axe > gain_sniper + 0.08);
        assert!(best_dim_axe == 0 || best_dim_axe == 1);
    }

    #[test]
    fn cm_ban_vs_pick_switching_and_strict_ban_exclusion() {
        let db = mock_db();
        let mut draft = DraftState {
            mode: DraftMode::CaptainsMode,
            my_side: Some(Side::Radiant),
            ..Default::default()
        };
        // Step 1 in CM is a BAN step; Radiant has AM picked (hypothetical mid-draft ban), so Axe is top ban!
        draft.radiant_picks[0] = Some(1);
        let report_ban = recommend(&db, &draft, &HashSet::new(), 5);
        // Done = 1 => CM step 2 (index 1) is Ban
        assert_eq!(report_ban.action_mode, DraftAction::Ban);
        assert_eq!(report_ban.recommendations[0].hero_id, 2);
        assert_eq!(report_ban.recommendations[0].action, DraftAction::Ban);

        // Now ban Axe (2) -> Axe MUST be strictly excluded from BOTH Pick and Ban recommendations!
        draft.set_slot(SlotTarget::RadiantBan(0), Some(2));
        let report_after_ban = recommend(&db, &draft, &HashSet::new(), 5);
        assert!(!report_after_ban.recommendations.iter().any(|r| r.hero_id == 2));
        assert!(!report_after_ban.ban_recommendations.iter().any(|r| r.hero_id == 2));

        // Switch to AllPick -> Pick mode; AP ban also strictly excludes hero
        let mut ap = DraftState {
            mode: DraftMode::AllPick,
            my_side: Some(Side::Radiant),
            ..Default::default()
        };
        ap.dire_picks[0] = Some(1);
        ap.add_ap_ban(2); // Axe banned in AP
        let rep_ap = recommend(&db, &ap, &HashSet::new(), 5);
        assert_eq!(rep_ap.action_mode, DraftAction::Pick);
        assert!(!rep_ap.recommendations.iter().any(|r| r.hero_id == 2));
        assert!(!rep_ap.recommendations.iter().any(|r| r.hero_id == 1));
    }

    #[test]
    fn radiant_dire_win_rate_balance_reflects_counters() {
        let db = mock_db();
        // Radiant has Axe (2), Dire has AM (1) -> Radiant must be favored (>52%)
        let bal = compute_draft_balance(&db, &[2], &[1]);
        assert!(
            bal.radiant_win_prob > 0.52,
            "expected Radiant favored with Axe vs AM, got {}",
            bal.radiant_win_prob
        );
        assert!((bal.radiant_win_prob + bal.dire_win_prob - 1.0).abs() < 1e-6);
        assert!(bal.summary.contains("天辉"));
    }

    #[test]
    fn real_opendota_matrix_end_to_end() {
        let bytes = include_bytes!("../../assets/meta_matrix.json");
        let db = HeroDb::from_json(bytes).expect("meta_matrix.json should parse");
        assert!(db.matrix.heroes.len() >= 120);

        let mut draft = DraftState {
            mode: DraftMode::AllPick,
            my_side: Some(Side::Radiant),
            ..Default::default()
        };
        draft.radiant_picks[0] = Some(11); // SF
        draft.radiant_picks[1] = Some(97); // Magnus
        draft.dire_picks[0] = Some(1); // AM
        draft.dire_picks[1] = Some(17); // Storm
        draft.add_ap_ban(2); // Axe banned

        let report = recommend(&db, &draft, &HashSet::new(), 5);
        assert_eq!(report.recommendations.len(), 5);
        assert!(!report.recommendations.iter().any(|r| r.hero_id == 2));
        assert!(!report.ban_recommendations.iter().any(|r| r.hero_id == 2));
        assert!(report.balance.radiant_win_prob > 0.1 && report.balance.radiant_win_prob < 0.9);
    }

    #[test]
    fn missing_matchup_hero_bex_150_scores_cleanly_without_outliers() {
        let bytes = include_bytes!("../../assets/meta_matrix.json");
        let db = HeroDb::from_json(bytes).expect("meta_matrix.json should parse");
        let bex = db.hero(150).expect("Bex id=150 must exist in meta_matrix.json");
        assert!(bex.winrate.is_finite() && (0.30..=0.70).contains(&bex.winrate));

        // Draft with Bex on Radiant vs enemy picks -> zero NaN, finite balance
        let mut draft = DraftState {
            mode: DraftMode::AllPick,
            my_side: Some(Side::Radiant),
            ..Default::default()
        };
        draft.radiant_picks[0] = Some(150);
        draft.dire_picks[0] = Some(1);
        draft.dire_picks[1] = Some(2);

        for lang in [Language::ZhCn, Language::EnUs] {
            let report = recommend_i18n(&db, &draft, &HashSet::new(), 5, lang);
            assert_eq!(report.recommendations.len(), 5);
            assert!(report.balance.radiant_win_prob.is_finite());
            assert!((0.10..=0.90).contains(&report.balance.radiant_win_prob));
            for r in &report.recommendations {
                assert!(r.win_prob.is_finite() && (0.05..=0.95).contains(&r.win_prob));
                assert!(r.delta_pct.is_finite() && r.delta_pct.abs() < 45.0);
                assert!(!r.reasons.is_empty());
            }
        }
    }

    #[test]
    fn v061_ban_ev_multiplicative_discounts_obscure_low_pick_threats() {
        let db = HeroDb::from_matrix(MetaMatrix {
            schema_version: 1,
            updated_at: "test".into(),
            source: "test".into(),
            heroes: vec![
                HeroData {
                    id: 1,
                    npc: "npc_dota_hero_antimage".into(),
                    zh: "敌法师".into(),
                    en: "Anti-Mage".into(),
                    aliases: vec![],
                    winrate: 0.50,
                    picks: 20_000,
                    roles_w: [1.0, 0.0, 0.0, 0.0, 0.0],
                    dims: [0.2, 0.3, 0.8, 0.4, 0.9, 0.2],
                    matchups: vec![[2, 500, 200], [3, 500, 200]],
                },
                HeroData {
                    id: 2,
                    npc: "npc_dota_hero_axe".into(),
                    zh: "斧王".into(),
                    en: "Axe".into(),
                    aliases: vec![],
                    winrate: 0.52,
                    picks: 45_000,
                    roles_w: [0.0, 0.0, 1.0, 0.0, 0.0],
                    dims: [0.9, 0.9, 0.3, 0.5, 0.3, 0.4],
                    matchups: vec![[1, 500, 300]],
                },
                HeroData {
                    id: 3,
                    npc: "npc_dota_hero_obscure".into(),
                    zh: "冷门克星".into(),
                    en: "Obscure Counter".into(),
                    aliases: vec![],
                    winrate: 0.52,
                    picks: 400,
                    roles_w: [0.0, 0.0, 1.0, 0.0, 0.0],
                    dims: [0.9, 0.9, 0.3, 0.5, 0.3, 0.4],
                    matchups: vec![[1, 500, 300]],
                },
            ],
        });
        let bans = recommend_bans(&db, &[1], &[], &HashSet::from([1]), 5);
        assert_eq!(bans[0].hero_id, 2, "Popular counter must beat identical obscure low-pick counter");
        assert!(bans[0].z_score > bans[1].z_score * 2.0);
    }
}
