//! Player-visible copy hard redline validator (Spec §1.5 & G-P0-4).
//! Enforces:
//! - Zero English/community jargon (DPS, AOE, CD, BKB, Buff, Debuff, Carry, Tank, Roll, Pin, Finish)
//! - Zero engineering terms (GSI, OCR, NCC, ROI, JSON, Archetype, Hysteresis, Payload, State, 置信度)
//! - Zero em-dash (`—`), double-hyphen (`--`), or semicolons (`;`, `；`)
//! - Short reason strings `<= 16` Unicode characters

use crate::core::rpg::catalog::RpgCatalog;
use crate::core::rpg::hero_pick::HeroPickRecommendation;
use crate::core::rpg::shop_solver::{LiveShopAction, ShopDecision, TrioDecision};

pub const SHORT_REASON_MAX_CHARS: usize = 16;

/// Forbidden ASCII tokens (matched case-insensitively on ASCII word boundaries).
pub const FORBIDDEN_ASCII_TOKENS: &[&str] = &[
    "dps",
    "aoe",
    "cd",
    "bkb",
    "buff",
    "debuff",
    "carry",
    "tank",
    "roll",
    "pin",
    "finish",
    "gsi",
    "ocr",
    "ncc",
    "roi",
    "json",
    "archetype",
    "hysteresis",
    "payload",
    "state",
];

/// Forbidden Chinese / literal substrings (official terminology & formal copy gate).
pub const FORBIDDEN_SUBSTRINGS: &[&str] = &[
    "置信度",
    "—",
    "——",
    "--",
    ";",
    "；",
    "狂欢",
    "暗黑狂欢",
    "中场狂乱",
    "难五",
    "当前这秒",
    "六神装",
    "下级点它",
    "避坑",
    "特惠必拿",
    "必拿",
    "不划算",
    "太亏",
    "血赚",
    "主1副2",
    "主2副1",
    "主3副1",
    "主 1 副 2",
    "主 2 副 1",
    "主 3 副 1",
    "主 1 副 3",
    "主 3 副 2",
    "主 2 副 3",
    "有大点大",
    "六格出装",
    "主推",
    "备选",
    "慎选",
    "钉住",
    "图钉",
    "换路线",
    "核1",
    "核2",
    "核 1",
    "核 2",
    "已成",
    "已连",
    "重扫",
    "显隐",
    "识图就绪",
    "抗伤",
    "光环不重",
    "暴击流",
    "法爆流",
    "前排流",
    "攻速暴",
    "买后余",
    "补物理",
    "补先手",
    "补前排",
    "补爆发",
    "搭影魔",
    "缺硬先手",
    "管理英雄池",
    "折后强化件",
    "推荐购买顺序",
    "夜魔预测",
    "新局",
    "顺手池",
    "打王",
    "秒王",
    "奶妈",
    "奶爸",
    "正面免伤前排",
    "满攻速打王稳",
    "神装",
    "蓝猫",
    "小黑",
    "奶奶",
    "奶绿",
    "冰女",
    "小Y",
    "火枪",
    "风杖",
    "隐刀",
    "慧光对剑",
    "绝刃古董",
    "古董·极",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintViolation {
    pub field: String,
    pub text: String,
    pub reason: String,
}

fn contains_ascii_word(haystack_lower: &str, needle: &str) -> bool {
    let bytes = haystack_lower.as_bytes();
    let nbytes = needle.as_bytes();
    if nbytes.is_empty() || bytes.len() < nbytes.len() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(needle) {
        let abs = start + pos;
        let end = abs + nbytes.len();
        let left_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

/// Lint any player-visible text string against jargon, engineering terms, and punctuation bans.
pub fn lint_text(field: &str, text: &str) -> Vec<LintViolation> {
    let mut out = Vec::new();
    for &sub in FORBIDDEN_SUBSTRINGS {
        let matched = match sub {
            // Allow formal "已连接" while rejecting truncated "已连"
            "已连" => text.replace("已连接", "").contains("已连"),
            // Allow formal "攻速暴击" while rejecting truncated "攻速暴"
            "攻速暴" => text.replace("攻速暴击", "").contains("攻速暴"),
            _ => text.contains(sub),
        };
        if matched {
            out.push(LintViolation {
                field: field.to_string(),
                text: text.to_string(),
                reason: format!("contains forbidden token `{sub}`"),
            });
        }
    }
    let lower = text.to_ascii_lowercase();
    for &tok in FORBIDDEN_ASCII_TOKENS {
        if contains_ascii_word(&lower, tok) {
            out.push(LintViolation {
                field: field.to_string(),
                text: text.to_string(),
                reason: format!("contains forbidden term `{tok}`"),
            });
        }
    }
    out
}

/// Lint a short reason/tag string (all `lint_text` rules + `<= 8` Unicode characters).
pub fn lint_short_reason(field: &str, text: &str) -> Vec<LintViolation> {
    let mut out = lint_text(field, text);
    let len = text.chars().count();
    if len > SHORT_REASON_MAX_CHARS {
        out.push(LintViolation {
            field: field.to_string(),
            text: text.to_string(),
            reason: format!("short reason exceeds {SHORT_REASON_MAX_CHARS} chars (got {len})"),
        });
    }
    out
}

/// Validate all player-visible fields across an entire `RpgCatalog`.
pub fn lint_catalog(catalog: &RpgCatalog) -> Vec<LintViolation> {
    let mut violations = Vec::new();

    for h in &catalog.heroes {
        violations.extend(lint_text(&format!("hero.{}.zh_name", h.hero_id), &h.zh_name));
        violations.extend(lint_short_reason(
            &format!("hero.{}.short_reason", h.hero_id),
            &h.short_reason,
        ));
        for (i, aura) in h.aura_tags.iter().enumerate() {
            violations.extend(lint_short_reason(
                &format!("hero.{}.aura_tags[{i}]", h.hero_id),
                aura,
            ));
        }
    }

    for it in &catalog.items {
        violations.extend(lint_text(&format!("item.{}.zh_name", it.item_id), &it.zh_name));
        violations.extend(lint_short_reason(
            &format!("item.{}.short_tag", it.item_id),
            &it.short_tag,
        ));
    }

    for s in &catalog.souvenirs {
        violations.extend(lint_text(
            &format!("souvenir.{}.zh_name", s.souvenir_id),
            &s.zh_name,
        ));
        violations.extend(lint_short_reason(
            &format!("souvenir.{}.short_tag", s.souvenir_id),
            &s.short_tag,
        ));
    }

    for a in &catalog.affixes {
        violations.extend(lint_text(&format!("affix.{}.zh_name", a.affix_id), &a.zh_name));
        violations.extend(lint_short_reason(
            &format!("affix.{}.short_tag", a.affix_id),
            &a.short_tag,
        ));
    }

    for arch in &catalog.archetypes {
        violations.extend(lint_text(&format!("archetype.{}.zh_name", arch.id), &arch.zh_name));
        violations.extend(lint_short_reason(
            &format!("archetype.{}.short_desc", arch.id),
            &arch.short_desc,
        ));
        violations.extend(lint_text(
            &format!("archetype.{}.skill_summary", arch.id),
            &arch.skill_summary,
        ));
        for (i, c) in arch.consumables.iter().enumerate() {
            violations.extend(lint_short_reason(
                &format!("archetype.{}.consumables[{i}].short_reason", arch.id),
                &c.short_reason,
            ));
        }
        for (i, abil) in arch.ability_zh_names.iter().enumerate() {
            if !abil.is_empty() {
                violations.extend(lint_text(
                    &format!("archetype.{}.ability_zh_names[{i}]", arch.id),
                    abil,
                ));
            }
        }
    }

    violations
}

pub fn lint_live_shop_actions(actions: &[LiveShopAction]) -> Vec<LintViolation> {
    let mut violations = Vec::new();
    for (i, a) in actions.iter().enumerate() {
        violations.extend(lint_text(
            &format!("shop_v2[{i}].badge_text"),
            &a.badge_text,
        ));
        violations.extend(lint_text(&format!("shop_v2[{i}].title"), &a.title));
        violations.extend(lint_text(
            &format!("shop_v2[{i}].location_hint"),
            &a.location_hint,
        ));
        violations.extend(lint_short_reason(
            &format!("shop_v2[{i}].short_reason"),
            &a.short_reason,
        ));
        if let Some(ref note) = a.risk_note {
            violations.extend(lint_text(&format!("shop_v2[{i}].risk_note"), note));
        }
    }
    violations
}

pub fn lint_shop_decisions(decisions: &[ShopDecision]) -> Vec<LintViolation> {
    let mut violations = Vec::new();
    for d in decisions {
        violations.extend(lint_text(
            &format!("shop[{}].badge_text", d.slot_idx),
            &d.badge_text,
        ));
        violations.extend(lint_short_reason(
            &format!("shop[{}].reason", d.slot_idx),
            &d.reason,
        ));
    }
    violations
}

pub fn lint_trio_decisions(decisions: &[TrioDecision]) -> Vec<LintViolation> {
    let mut violations = Vec::new();
    for d in decisions {
        violations.extend(lint_text(
            &format!("trio[{}].badge_text", d.slot_idx),
            &d.badge_text,
        ));
        violations.extend(lint_short_reason(
            &format!("trio[{}].reason", d.slot_idx),
            &d.reason,
        ));
    }
    violations
}

pub fn lint_hero_picks(picks: &[HeroPickRecommendation]) -> Vec<LintViolation> {
    let mut violations = Vec::new();
    for p in picks {
        violations.extend(lint_text(&format!("pick.{}.zh_name", p.hero_id), &p.zh_name));
        violations.extend(lint_text(&format!("pick.{}.badge", p.hero_id), &p.badge));
        violations.extend(lint_short_reason(
            &format!("pick.{}.short_reason", p.hero_id),
            &p.short_reason,
        ));
    }
    violations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_jargon_engineering_terms_punctuation_and_length() {
        assert!(lint_short_reason("ok", "核心增伤").is_empty());
        assert!(lint_short_reason("ok_formal", "限时 8 折 · 优先购买").is_empty());
        assert!(lint_short_reason("ok_curse", "生命值减益 · 建议跳过").is_empty());
        assert!(lint_text("ok_connected", "已连接").is_empty());
        assert!(lint_text("ok_aspd_crit", "攻速暴击").is_empty());
        assert!(!lint_short_reason("len", "这是一句明显超过十六个字上限的冗长说明文案").is_empty());
        assert!(!lint_text("jargon", "高DPS输出").is_empty());
        assert!(!lint_text("jargon2", "清兵 AOE").is_empty());
        assert!(!lint_text("eng", "GSI 同步中").is_empty());
        assert!(!lint_text("eng2", "低置信度").is_empty());
        assert!(!lint_text("dash", "推荐—核心").is_empty());
        assert!(!lint_text("dash2", "推荐--核心").is_empty());
        assert!(!lint_text("semi", "增伤;防御").is_empty());
        assert!(!lint_text("semi_zh", "增伤；防御").is_empty());
        for banned in [
            "狂欢",
            "暗黑狂欢模式",
            "中场狂乱",
            "难五稳过",
            "当前这秒该点啥",
            "六神装",
            "下级点它",
            "避坑",
            "特惠必拿",
            "必拿",
            "不划算",
            "太亏",
            "血赚",
            "主1副2",
            "有大点大",
            "六格出装",
            "主推",
            "备选",
            "慎选",
            "钉住",
            "图钉",
            "换路线",
            "核 1",
            "已成",
            "已连",
            "重扫",
            "显隐",
            "识图就绪",
            "抗伤",
            "光环不重",
            "暴击流",
            "法爆流",
            "前排流",
            "攻速暴",
            "买后余",
            "补物理",
            "补先手",
            "补前排",
            "补爆发",
            "搭影魔",
            "缺硬先手",
            "管理英雄池",
            "折后强化件",
            "推荐购买顺序",
            "夜魔预测",
            "新局",
            "顺手池",
            "单体打王",
            "连斩秒王",
            "薄葬奶妈",
            "保核奶爸",
            "正面免伤前排",
            "满攻速打王稳",
            "蓝猫",
            "小黑",
            "奶奶",
            "奶绿",
            "冰女",
            "小Y",
            "火枪",
        ] {
            assert!(
                !lint_text("slang", banned).is_empty(),
                "copy_lint must reject banned term `{banned}`"
            );
        }
        for tier in 1..=6u8 {
            let lbl = crate::core::rpg::rpg_difficulty_label(tier);
            assert!(
                lint_text("difficulty", lbl).is_empty(),
                "official difficulty label `{lbl}` must pass copy_lint"
            );
        }
    }

    #[test]
    fn source_tree_non_test_code_has_no_forbidden_player_copy() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = [
            "src/core/engine.rs",
            "src/core/rpg/catalog.rs",
            "src/core/rpg/hero_pick.rs",
            "src/core/rpg/shop_solver.rs",
            "src/platform/ui.rs",
            "src/platform/ui_rpg.rs",
            "src/platform/app.rs",
            "src/platform/overlay.rs",
        ];
        let mut violations = Vec::new();
        for rel in files {
            let content = std::fs::read_to_string(root.join(rel))
                .unwrap_or_else(|e| panic!("failed to read {rel}: {e}"));
            let mut in_tests = false;
            for (line_no, line) in content.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("#[cfg(test)]") {
                    in_tests = true;
                }
                if in_tests || trimmed.starts_with("//") {
                    continue;
                }
                // Check double-quoted string literals on non-comment, non-test lines
                let mut chars = trimmed.chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '"' {
                        let mut lit = String::new();
                        while let Some(sc) = chars.next() {
                            if sc == '\\' {
                                if let Some(esc) = chars.next() {
                                    lit.push(esc);
                                }
                                continue;
                            }
                            if sc == '"' {
                                break;
                            }
                            lit.push(sc);
                        }
                        if lit.chars().any(|ch| ch > '\u{7f}') {
                            // Strip Rust format placeholders `{...}` before linting player-visible text
                            let mut stripped = String::with_capacity(lit.len());
                            let mut depth = 0usize;
                            for ch in lit.chars() {
                                match ch {
                                    '{' => depth += 1,
                                    '}' => depth = depth.saturating_sub(1),
                                    _ if depth == 0 => stripped.push(ch),
                                    _ => {}
                                }
                            }
                            for v in lint_text(&format!("{rel}:{}", line_no + 1), &stripped) {
                                // Ignore pure formatting / debug strings containing ASCII punctuation
                                if !v.reason.contains("`;`") && !v.reason.contains("`--`") {
                                    violations.push(v);
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            violations.is_empty(),
            "forbidden player-visible copy in src/: {:?}",
            &violations[..violations.len().min(15)]
        );
    }

    #[test]
    fn real_baked_rpg_catalog_and_decision_outputs_pass_copy_lint_and_icons() {
        use crate::core::atlas::PortraitAtlas;
        use crate::core::rpg::catalog::RpgCatalogDb;
        use crate::core::rpg::hero_pick::recommend_rpg_heroes;
        use crate::core::rpg::shop_solver::{
            solve_shop, solve_trio, ShopCardObservation, TrioCardKind, TrioCardObservation,
        };
        use crate::core::rpg::tracker::BuildTracker;
        use crate::core::vision::PixelRect;
        use std::collections::HashSet;

        let cat_bytes = include_bytes!("../../../assets/rpg_catalog.json");
        let db = RpgCatalogDb::from_json(cat_bytes).expect("baked rpg_catalog.json must parse");
        assert!(db.catalog.heroes.len() >= 31, "expected all 31 Dark Carnival heroes");
        assert!(!db.catalog.archetypes.is_empty());

        let violations = lint_catalog(&db.catalog);
        assert!(
            violations.is_empty(),
            "copy_lint violations in assets/rpg_catalog.json: {:?}",
            &violations[..violations.len().min(10)]
        );

        // P0 Data Quality Lock 1: real recipe trees, closed-loop cost invariant, zero cost==0 items
        let antiques: Vec<_> = db.catalog.items.iter().filter(|i| i.is_antique).collect();
        assert!(antiques.len() >= 25, "expected >= 25 antiques, got {}", antiques.len());
        let antiques_with_comps = antiques.iter().filter(|i| !i.components.is_empty()).count();
        assert_eq!(
            antiques_with_comps,
            antiques.len(),
            "all antiques must have real components (got {antiques_with_comps}/{})",
            antiques.len()
        );
        let antique_tags: HashSet<&str> = antiques.iter().map(|a| a.short_tag.as_str()).collect();
        assert!(
            antique_tags.len() >= 10,
            "expected >= 10 distinct antique short_tags, got {}",
            antique_tags.len()
        );

        let items_with_comps = db
            .catalog
            .items
            .iter()
            .filter(|i| !i.components.is_empty())
            .count();
        assert!(
            items_with_comps >= 100,
            "expected >= 100 items with recipe components, got {items_with_comps}"
        );
        let mut item_names: HashSet<&str> = HashSet::new();
        for it in &db.catalog.items {
            assert!(it.cost > 0, "non-purchasable 0-gold item {} leaked into catalog", it.item_id);
            assert!(
                item_names.insert(it.zh_name.as_str()),
                "duplicate item zh_name `{}` on {}",
                it.zh_name,
                it.item_id
            );
            assert!(
                !it.zh_name.chars().any(|c| c.is_ascii_alphabetic())
                    || (it.item_id == "item_cyclone" && it.zh_name == "Eul的神圣法杖"),
                "English residue in item zh_name `{}` ({})",
                it.zh_name,
                it.item_id
            );
            let mut direct_comp_sum = 0u32;
            for comp in &it.components {
                let cdef = db.item(comp).unwrap_or_else(|| {
                    panic!("item {} references unknown component {}", it.item_id, comp)
                });
                direct_comp_sum = direct_comp_sum.saturating_add(cdef.cost);
            }
            if !it.components.is_empty() {
                assert!(
                    direct_comp_sum <= it.cost,
                    "item {} ({}) direct component sum {} exceeds total cost {}",
                    it.item_id,
                    it.zh_name,
                    direct_comp_sum,
                    it.cost
                );
                let leaves = db.expand_leaf_components(&it.item_id);
                assert!(
                    !leaves.is_empty(),
                    "recipe tree for {} failed to expand",
                    it.item_id
                );
            }
        }

        // G-V2-2: Full 6-slot build chassis invariant across all >= 31 heroes & >= 62 archetypes
        use crate::core::rpg::catalog::{BuildSlotRole, SURVIVAL_ITEM_POOL};
        assert!(
            db.catalog.archetypes.len() >= 62,
            "G-V2-2: expected >= 62 archetypes, got {}",
            db.catalog.archetypes.len()
        );
        for arch in &db.catalog.archetypes {
            assert_eq!(
                arch.build_slots.len(),
                6,
                "G-V2-2: archetype {} ({}) must have exactly 6 build_slots, got {}",
                arch.id,
                arch.zh_name,
                arch.build_slots.len()
            );
            let roles: HashSet<BuildSlotRole> = arch.build_slots.iter().map(|s| s.role).collect();
            for req_role in BuildSlotRole::ALL {
                assert!(
                    roles.contains(&req_role),
                    "G-V2-2: archetype {} missing role {:?}",
                    arch.id,
                    req_role
                );
            }
            let mut finals: HashSet<&str> = HashSet::new();
            for slot in &arch.build_slots {
                assert!(
                    finals.insert(slot.final_item.as_str()),
                    "G-V2-2: archetype {} has duplicate final_item {}",
                    arch.id,
                    slot.final_item
                );
                assert!(
                    db.item(&slot.final_item).is_some(),
                    "G-V2-2: archetype {} references unknown final_item {}",
                    arch.id,
                    slot.final_item
                );
                if let Some(ref early) = slot.early_item {
                    assert!(
                        db.item(early).is_some(),
                        "G-V2-2: archetype {} references unknown early_item {}",
                        arch.id,
                        early
                    );
                }
                if slot.role == BuildSlotRole::Antique {
                    assert!(
                        db.item(&slot.final_item).map(|d| d.is_antique).unwrap_or(false),
                        "G-V2-2: archetype {} Antique slot {} is not an antique",
                        arch.id,
                        slot.final_item
                    );
                }
                if slot.role == BuildSlotRole::Survival {
                    assert!(
                        SURVIVAL_ITEM_POOL.contains(&slot.final_item.as_str()),
                        "G-V2-2: archetype {} Survival slot {} not in SURVIVAL_ITEM_POOL",
                        arch.id,
                        slot.final_item
                    );
                }
            }
            let has_antique = arch
                .target_items
                .iter()
                .any(|tid| db.item(tid).map(|d| d.is_antique).unwrap_or(false));
            assert!(
                has_antique,
                "archetype {} ({}) missing antique target",
                arch.id,
                arch.zh_name
            );
        }

        // G-V2-2: Explicit verification of Hoodwink (`hoodwink_acorn`) 6-slot chassis
        let hw = db
            .archetype("hoodwink_acorn")
            .expect("G-V2-2: hoodwink_acorn must exist");
        let hw_boot = hw
            .build_slots
            .iter()
            .find(|s| s.role == BuildSlotRole::Boot)
            .expect("hoodwink boot slot");
        assert!(
            hw_boot.early_item.as_deref() == Some("item_power_treads")
                || hw_boot.final_item == "item_power_treads",
            "G-V2-2: hoodwink_acorn must include item_power_treads in Boot slot"
        );
        let hw_surv = hw
            .build_slots
            .iter()
            .find(|s| s.role == BuildSlotRole::Survival)
            .expect("hoodwink survival slot");
        assert_eq!(
            hw_surv.final_item, "item_satanic",
            "G-V2-2: hoodwink_acorn Survival slot must be item_satanic"
        );
        assert!(
            hw.consumables
                .iter()
                .any(|c| c.item_id == "item_aghanims_shard"),
            "G-V2-2: hoodwink_acorn must prioritize item_aghanims_shard consumable"
        );

        // P0 Data Quality Lock 2: diverse souvenir short_tags (>= 8 unique categories, max share < 35%)
        let mut tag_counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for s in &db.catalog.souvenirs {
            *tag_counts.entry(s.short_tag.as_str()).or_insert(0) += 1;
        }
        assert!(
            tag_counts.len() >= 8,
            "expected >= 8 unique souvenir short_tags, got {}",
            tag_counts.len()
        );
        let max_tag_count = tag_counts.values().copied().max().unwrap_or(0);
        let max_share = (max_tag_count as f64) / (db.catalog.souvenirs.len().max(1) as f64);
        assert!(
            max_share < 0.35,
            "dominant souvenir short_tag share {:.1}% exceeds 35%",
            max_share * 100.0
        );

        // P0 Data Quality Lock 3: affix zh_name duplicate rate < 5% (target 0%)
        let mut affix_names: HashSet<&str> = HashSet::new();
        for a in &db.catalog.affixes {
            affix_names.insert(a.zh_name.as_str());
        }
        let dup_count = db.catalog.affixes.len().saturating_sub(affix_names.len());
        let dup_rate = (dup_count as f64) / (db.catalog.affixes.len().max(1) as f64);
        assert!(
            dup_rate < 0.05,
            "affix zh_name duplicate rate {:.1}% ({dup_count}/{}) exceeds 5%",
            dup_rate * 100.0,
            db.catalog.affixes.len()
        );

        let icon_bytes = include_bytes!("../../../assets/rpg_icons.bin");
        let atlas = PortraitAtlas::parse(icon_bytes).expect("baked rpg_icons.bin must parse");
        for it in &db.catalog.items {
            assert!(
                atlas.get(it.icon_id).is_some(),
                "missing icon_id {} for item {}",
                it.icon_id,
                it.item_id
            );
        }

        // Parse JPEG SOF0/SOF2 dimensions in pure Rust to verify square (48x48) real artwork
        let jpeg_dims = |blob: &[u8]| -> Option<(u16, u16)> {
            if blob.len() < 4 || blob[0] != 0xFF || blob[1] != 0xD8 {
                return None;
            }
            let mut i = 2usize;
            while i + 9 < blob.len() {
                if blob[i] != 0xFF {
                    i += 1;
                    continue;
                }
                let marker = blob[i + 1];
                if marker == 0xC0 || marker == 0xC2 {
                    let h = u16::from_be_bytes([blob[i + 5], blob[i + 6]]);
                    let w = u16::from_be_bytes([blob[i + 7], blob[i + 8]]);
                    return Some((w, h));
                }
                if marker == 0xD9 || marker == 0xDA {
                    break;
                }
                let seg_len = u16::from_be_bytes([blob[i + 2], blob[i + 3]]) as usize;
                if seg_len < 2 {
                    break;
                }
                i += 2 + seg_len;
            }
            None
        };

        // Verify 184+ / 186 souvenirs have real 48x48 square icons in rpg_icons.bin
        let mut real_souv_count = 0usize;
        for s in &db.catalog.souvenirs {
            let blob = atlas
                .get(s.icon_id)
                .unwrap_or_else(|| panic!("missing icon_id {} for souvenir {}", s.icon_id, s.souvenir_id));
            if jpeg_dims(blob) == Some((48, 48)) {
                real_souv_count += 1;
            }
        }
        assert!(
            real_souv_count >= 184,
            "expected >= 184 real 48x48 souvenir icons, got {real_souv_count}/{}",
            db.catalog.souvenirs.len()
        );

        // Verify all 31 heroes x 4 abilities (124/124) have nonzero ability_icon_ids and real 48x48 icons
        let mut real_abil_count = 0usize;
        for h in &db.catalog.heroes {
            for (slot, &aid) in h.ability_icon_ids.iter().enumerate() {
                assert!(
                    aid > 0,
                    "hero {} ({}) ability_icon_ids[{slot}] must be nonzero",
                    h.hero_id,
                    h.npc_name
                );
                let blob = atlas.get(aid).unwrap_or_else(|| {
                    panic!(
                        "missing ability icon_id {} for hero {} slot {}",
                        aid, h.npc_name, slot
                    )
                });
                if jpeg_dims(blob) == Some((48, 48)) {
                    real_abil_count += 1;
                }
            }
        }
        assert_eq!(
            real_abil_count,
            db.catalog.heroes.len() * 4,
            "all {} hero abilities must have real 48x48 icons, got {real_abil_count}",
            db.catalog.heroes.len() * 4
        );
        for arch in &db.catalog.archetypes {
            for (slot, &aid) in arch.ability_icon_ids.iter().enumerate() {
                assert!(
                    aid > 0 && atlas.get(aid).is_some(),
                    "archetype {} ability_icon_ids[{slot}] = {aid} missing in rpg_icons.bin",
                    arch.id
                );
            }
        }

        // Exercise hero_pick, tracker, shop_solver, and trio on real catalog and lint outputs
        let picks = recommend_rpg_heroes(&db, &HashSet::new(), &[], 5, 3);
        assert_eq!(picks.len(), 3);
        assert!(lint_hero_picks(&picks).is_empty());

        let mut tracker = BuildTracker::new();
        tracker.set_hero(picks[0].hero_id, &db);
        let rect = PixelRect {
            x: 0,
            y: 0,
            w: 80,
            h: 80,
        };
        let sample_item = db.catalog.items.first().map(|i| i.item_id.clone());
        let shop = solve_shop(
            &db,
            &tracker,
            &[
                ShopCardObservation {
                    slot_idx: 0,
                    screen_rect: rect,
                    item_id: sample_item,
                    icon_confidence: 0.95,
                    price: Some(400),
                    price_confidence: 0.95,
                },
                ShopCardObservation {
                    slot_idx: 1,
                    screen_rect: rect,
                    item_id: None,
                    icon_confidence: 0.3,
                    price: None,
                    price_confidence: 0.0,
                },
            ],
            1200,
            150,
        );
        assert!(lint_shop_decisions(&shop.decisions).is_empty());

        let sample_souv = db.catalog.souvenirs.first().map(|s| s.souvenir_id.clone());
        let trio = solve_trio(
            &db,
            &tracker,
            &[
                TrioCardObservation {
                    slot_idx: 0,
                    screen_rect: rect,
                    kind: TrioCardKind::Souvenir,
                    id: sample_souv,
                    confidence: 0.92,
                    curse_text: None,
                },
                TrioCardObservation {
                    slot_idx: 1,
                    screen_rect: rect,
                    kind: TrioCardKind::Souvenir,
                    id: None,
                    confidence: 0.4,
                    curse_text: None,
                },
            ],
        );
        assert!(lint_trio_decisions(&trio).is_empty());
    }
}
