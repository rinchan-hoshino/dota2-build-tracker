//! Chinese localization, jargon-free tags, and curated hero/archetype metadata for Dark Carnival Act II.
//! Every player-visible string here is strictly compliant with `fulcrum::core::rpg::copy_lint`.

use fulcrum::core::rpg::catalog::ArchetypeProfile;
use fulcrum::core::rpg::copy_lint::{FORBIDDEN_ASCII_TOKENS, FORBIDDEN_SUBSTRINGS};

pub struct RpgHeroZhMeta {
    pub npc: &'static str,
    pub fallback_id: u16,
    pub zh_name: &'static str,
    pub default_unlocked: bool,
    pub aura_tags: &'static [&'static str],
    /// [前排抗伤, 清兵爆发, 单体输出, 控场保人]
    pub role_dims: [f32; 4],
    pub short_reason: &'static str,
    pub arch1_id: &'static str,
    pub arch1_zh: &'static str,
    pub arch1_desc: &'static str,
    pub arch1_skill_order: &'static [u8],
    pub arch1_skill_summary: &'static str,
    pub arch1_targets: &'static [&'static str],
    pub arch2_id: &'static str,
    pub arch2_zh: &'static str,
    pub arch2_desc: &'static str,
    pub arch2_skill_order: &'static [u8],
    pub arch2_skill_summary: &'static str,
    pub arch2_targets: &'static [&'static str],
}

pub const RPG_HEROES_ZH: &[RpgHeroZhMeta] = &[
    RpgHeroZhMeta {
        npc: "npc_dota_hero_legion_commander",
        fallback_id: 104,
        zh_name: "军团指挥官",
        default_unlocked: true,
        aura_tags: &["攻速", "回血"],
        role_dims: [0.85, 0.65, 0.90, 0.55],
        short_reason: "前排单体稳健",
        arch1_id: "lc_duel_crit",
        arch1_zh: "决斗物理暴击",
        arch1_desc: "高攻速单体输出",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_mjollnir", "item_satanic", "item_assault"],
        arch2_id: "lc_thorn_tank",
        arch2_zh: "刃甲反伤前排",
        arch2_desc: "前排承伤反击",
        arch2_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch2_targets: &["item_blade_mail", "item_heart", "item_assault", "item_crimson_guard"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_hoodwink",
        fallback_id: 123,
        zh_name: "森海飞霞",
        default_unlocked: true,
        aura_tags: &["破甲"],
        role_dims: [0.25, 0.92, 0.72, 0.78],
        short_reason: "清兵控制出色",
        arch1_id: "hoodwink_acorn",
        arch1_zh: "弹射物理暴击",
        arch1_desc: "范围弹射清兵",
        arch1_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch1_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_mjollnir", "item_desolator", "item_butterfly"],
        arch2_id: "hoodwink_magic",
        arch2_zh: "连环法术爆发",
        arch2_desc: "高额法术清场",
        arch2_skill_order: &[0, 1, 1, 0, 1, 3, 1, 0, 0, 2, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 W · 次选 Q · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_ethereal_blade", "item_ultimate_scepter"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_muerta",
        fallback_id: 138,
        zh_name: "琼英碧灵",
        default_unlocked: true,
        aura_tags: &["法术增伤"],
        role_dims: [0.20, 0.88, 0.95, 0.50],
        short_reason: "高爆发单体",
        arch1_id: "muerta_gunslinger",
        arch1_zh: "双枪连续射击",
        arch1_desc: "高频魔法普攻",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_mjollnir", "item_greater_crit", "item_revenants_brooch", "item_hurricane_pike"],
        arch2_id: "muerta_veil_burst",
        arch2_zh: "幽冥法术爆发",
        arch2_desc: "终极技能高爆发",
        arch2_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_yasha_and_kaya", "item_bloodthorn", "item_refresher"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_techies",
        fallback_id: 105,
        zh_name: "工程师",
        default_unlocked: false,
        aura_tags: &["减魔抗"],
        role_dims: [0.30, 0.95, 0.70, 0.65],
        short_reason: "范围清兵出色",
        arch1_id: "techies_mines",
        arch1_zh: "雷区范围爆发",
        arch1_desc: "高频范围爆炸",
        arch1_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_ethereal_blade", "item_kaya_and_sange", "item_shivas_guard"],
        arch2_id: "techies_rightclick",
        arch2_zh: "远程物理输出",
        arch2_desc: "超远射程输出",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_hurricane_pike", "item_mjollnir", "item_greater_crit", "item_moon_shard"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_kez",
        fallback_id: 145,
        zh_name: "凯",
        default_unlocked: false,
        aura_tags: &["暴击"],
        role_dims: [0.55, 0.80, 0.92, 0.50],
        short_reason: "近战爆发输出",
        arch1_id: "kez_katana",
        arch1_zh: "长刀物理暴击",
        arch1_desc: "连击高额爆发",
        arch1_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_satanic", "item_desolator", "item_butterfly"],
        arch2_id: "kez_sai",
        arch2_zh: "双叉攻速连击",
        arch2_desc: "高频攻速吸血",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_mjollnir", "item_bloodthorn", "item_satanic", "item_skadi"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_venomancer",
        fallback_id: 40,
        zh_name: "剧毒术士",
        default_unlocked: true,
        aura_tags: &["减速", "减魔抗"],
        role_dims: [0.40, 0.90, 0.72, 0.65],
        short_reason: "持续毒伤稳健",
        arch1_id: "veno_wards",
        arch1_zh: "守卫推进输出",
        arch1_desc: "召唤守卫输出",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_shivas_guard", "item_kaya_and_sange", "item_bloodstone"],
        arch2_id: "veno_plague",
        arch2_zh: "剧毒持续法伤",
        arch2_desc: "范围持续魔法伤害",
        arch2_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch2_targets: &["item_ethereal_blade", "item_octarine_core", "item_ultimate_scepter", "item_heart"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_largo",
        fallback_id: 155,
        zh_name: "拉戈",
        default_unlocked: false,
        aura_tags: &["回血", "攻速"],
        role_dims: [0.65, 0.70, 0.72, 0.85],
        short_reason: "团队增益出色",
        arch1_id: "largo_support",
        arch1_zh: "光环团队辅助",
        arch1_desc: "团队增伤与防护",
        arch1_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch1_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch1_targets: &["item_guardian_greaves", "item_octarine_core", "item_shivas_guard", "item_pipe"],
        arch2_id: "largo_carry",
        arch2_zh: "战歌持续输出",
        arch2_desc: "高攻速持续输出",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_mjollnir", "item_greater_crit", "item_assault", "item_satanic"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_snapfire",
        fallback_id: 128,
        zh_name: "电炎绝手",
        default_unlocked: true,
        aura_tags: &["减甲"],
        role_dims: [0.45, 0.90, 0.88, 0.60],
        short_reason: "清兵单体兼备",
        arch1_id: "snap_shredder",
        arch1_zh: "连射物理暴击",
        arch1_desc: "破甲连射爆发",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_desolator", "item_mjollnir", "item_hurricane_pike"],
        arch2_id: "snap_kisses",
        arch2_zh: "火炮范围爆发",
        arch2_desc: "超远范围轰炸",
        arch2_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_shivas_guard", "item_refresher"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_mirana",
        fallback_id: 9,
        zh_name: "米拉娜",
        default_unlocked: true,
        aura_tags: &["攻速", "移速"],
        role_dims: [0.30, 0.82, 0.80, 0.72],
        short_reason: "机动清兵稳健",
        arch1_id: "mirana_starstorm",
        arch1_zh: "流星法术爆发",
        arch1_desc: "高频范围法术",
        arch1_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_ultimate_scepter", "item_kaya_and_sange", "item_ethereal_blade"],
        arch2_id: "mirana_leap_crit",
        arch2_zh: "跳跃物理暴击",
        arch2_desc: "高攻速远程输出",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_mjollnir", "item_greater_crit", "item_butterfly", "item_satanic"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_lina",
        fallback_id: 25,
        zh_name: "莉娜",
        default_unlocked: true,
        aura_tags: &["攻速"],
        role_dims: [0.22, 0.94, 0.92, 0.55],
        short_reason: "高攻速爆发输出",
        arch1_id: "lina_fiery_crit",
        arch1_zh: "炽魂攻速暴击",
        arch1_desc: "高攻速物理爆发",
        arch1_skill_order: &[0, 2, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_mjollnir", "item_satanic", "item_hurricane_pike"],
        arch2_id: "lina_spell_nuke",
        arch2_zh: "烈焰技能连发",
        arch2_desc: "技能连招清场",
        arch2_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_ethereal_blade", "item_ultimate_scepter"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_crystal_maiden",
        fallback_id: 5,
        zh_name: "水晶室女",
        default_unlocked: true,
        aura_tags: &["回蓝"],
        role_dims: [0.25, 0.85, 0.60, 0.92],
        short_reason: "全队回蓝控制",
        arch1_id: "cm_freezing_field",
        arch1_zh: "极寒领域爆发",
        arch1_desc: "范围冰霜清场",
        arch1_skill_order: &[0, 2, 1, 2, 0, 3, 0, 0, 2, 2, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch1_targets: &["item_ultimate_scepter", "item_octarine_core", "item_shivas_guard", "item_bloodstone"],
        arch2_id: "cm_aura_guard",
        arch2_zh: "回蓝控制辅助",
        arch2_desc: "团队续航与防护",
        arch2_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch2_targets: &["item_guardian_greaves", "item_pipe", "item_glimmer_cape", "item_octarine_core"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_sniper",
        fallback_id: 35,
        zh_name: "狙击手",
        default_unlocked: true,
        aura_tags: &["攻速"],
        role_dims: [0.15, 0.88, 0.96, 0.35],
        short_reason: "远程持续输出",
        arch1_id: "sniper_crit_cannon",
        arch1_zh: "远程物理暴击",
        arch1_desc: "远程暴击输出",
        arch1_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_mjollnir", "item_hurricane_pike", "item_satanic"],
        arch2_id: "sniper_shrapnel",
        arch2_zh: "霰弹范围清兵",
        arch2_desc: "大范围减速清场",
        arch2_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_ultimate_scepter", "item_ethereal_blade"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_shredder",
        fallback_id: 98,
        zh_name: "伐木机",
        default_unlocked: false,
        aura_tags: &["护甲"],
        role_dims: [0.95, 0.88, 0.65, 0.45],
        short_reason: "前排承伤清兵",
        arch1_id: "timber_bloodstone",
        arch1_zh: "活甲吸血前排",
        arch1_desc: "高护甲承伤清场",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_bloodstone", "item_shivas_guard", "item_octarine_core", "item_kaya_and_sange"],
        arch2_id: "timber_chakram",
        arch2_zh: "锯盘范围爆发",
        arch2_desc: "双锯盘范围清兵",
        arch2_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch2_targets: &["item_ultimate_scepter", "item_octarine_core", "item_heart", "item_pipe"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_gyrocopter",
        fallback_id: 72,
        zh_name: "矮人直升机",
        default_unlocked: true,
        aura_tags: &["攻速"],
        role_dims: [0.35, 0.96, 0.88, 0.45],
        short_reason: "散射范围清兵",
        arch1_id: "gyro_flak_crit",
        arch1_zh: "高射散射暴击",
        arch1_desc: "多重散射清场",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_satanic", "item_butterfly", "item_ultimate_scepter"],
        arch2_id: "gyro_barrage",
        arch2_zh: "弹幕法术爆发",
        arch2_desc: "高频近距离法伤",
        arch2_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_bloodstone", "item_shivas_guard"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_troll_warlord",
        fallback_id: 95,
        zh_name: "巨魔战将",
        default_unlocked: false,
        aura_tags: &["攻速", "吸血"],
        role_dims: [0.70, 0.72, 0.96, 0.40],
        short_reason: "吸血攻速输出",
        arch1_id: "troll_frenzy",
        arch1_zh: "狂热吸血输出",
        arch1_desc: "高攻速单体输出",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_satanic", "item_greater_crit", "item_mjollnir", "item_butterfly"],
        arch2_id: "troll_axes",
        arch2_zh: "旋风斧清兵",
        arch2_desc: "致盲减伤与清兵",
        arch2_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch2_targets: &["item_bfury", "item_satanic", "item_assault", "item_skadi"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_kunkka",
        fallback_id: 23,
        zh_name: "昆卡",
        default_unlocked: true,
        aura_tags: &["减伤"],
        role_dims: [0.85, 0.90, 0.80, 0.80],
        short_reason: "范围减伤清兵",
        arch1_id: "kunkka_tidebringer",
        arch1_zh: "潮汐使者暴击",
        arch1_desc: "暴击分裂清场",
        arch1_skill_order: &[1, 0, 1, 2, 1, 3, 1, 0, 0, 0, 2, 3, 2, 2, 3],
        arch1_skill_summary: "优先 W · 次选 Q · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_silver_edge", "item_assault", "item_satanic"],
        arch2_id: "kunkka_torrent",
        arch2_zh: "洪流控制法伤",
        arch2_desc: "范围击飞控制",
        arch2_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch2_targets: &["item_ultimate_scepter", "item_octarine_core", "item_shivas_guard", "item_refresher"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_dark_seer",
        fallback_id: 55,
        zh_name: "黑暗贤者",
        default_unlocked: false,
        aura_tags: &["移速", "护甲"],
        role_dims: [0.75, 0.85, 0.55, 0.90],
        short_reason: "聚怪控制出色",
        arch1_id: "ds_shell_aura",
        arch1_zh: "离子壳聚怪",
        arch1_desc: "聚怪配合团队输出",
        arch1_skill_order: &[1, 0, 1, 2, 1, 3, 1, 0, 0, 0, 2, 3, 2, 2, 3],
        arch1_skill_summary: "优先 W · 次选 Q · 终极技能优先",
        arch1_targets: &["item_guardian_greaves", "item_shivas_guard", "item_octarine_core", "item_pipe"],
        arch2_id: "ds_wall_refresher",
        arch2_zh: "双墙团战控制",
        arch2_desc: "双终极技能控制",
        arch2_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch2_targets: &["item_refresher", "item_octarine_core", "item_crimson_guard", "item_heart"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_axe",
        fallback_id: 2,
        zh_name: "斧王",
        default_unlocked: true,
        aura_tags: &["护甲"],
        role_dims: [0.98, 0.82, 0.65, 0.85],
        short_reason: "强力前排承伤",
        arch1_id: "axe_helix_tank",
        arch1_zh: "反击螺旋前排",
        arch1_desc: "嘲讽聚怪反击",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_blade_mail", "item_heart", "item_crimson_guard", "item_shivas_guard"],
        arch2_id: "axe_culling_carry",
        arch2_zh: "斩杀攻速输出",
        arch2_desc: "护甲叠加物理输出",
        arch2_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch2_targets: &["item_mjollnir", "item_assault", "item_satanic", "item_heart"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_void_spirit",
        fallback_id: 126,
        zh_name: "虚无之灵",
        default_unlocked: false,
        aura_tags: &["护盾"],
        role_dims: [0.65, 0.86, 0.82, 0.72],
        short_reason: "高机动生存出色",
        arch1_id: "vs_spell_shield",
        arch1_zh: "护盾法术爆发",
        arch1_desc: "高额护盾法术清场",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_kaya_and_sange", "item_ultimate_scepter", "item_shivas_guard"],
        arch2_id: "vs_crit_slash",
        arch2_zh: "太虚物理暴击",
        arch2_desc: "终极技能暴击输出",
        arch2_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch2_targets: &["item_greater_crit", "item_bloodthorn", "item_satanic", "item_skadi"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_invoker",
        fallback_id: 74,
        zh_name: "祈求者",
        default_unlocked: false,
        aura_tags: &["攻速", "减甲"],
        role_dims: [0.35, 0.94, 0.88, 0.82],
        short_reason: "全能高伤清场",
        arch1_id: "invoker_exort_burst",
        arch1_zh: "火雷法术爆发",
        arch1_desc: "范围技能爆发清场",
        arch1_skill_order: &[2, 1, 2, 0, 2, 2, 1, 2, 1, 1, 2, 2, 1, 1, 0],
        arch1_skill_summary: "优先火球 · 次选雷球 · 冰球过渡",
        arch1_targets: &["item_octarine_core", "item_refresher", "item_ultimate_scepter", "item_kaya_and_sange"],
        arch2_id: "invoker_alacrity",
        arch2_zh: "灵动攻速输出",
        arch2_desc: "高攻速灵动输出",
        arch2_skill_order: &[1, 2, 1, 2, 1, 2, 1, 2, 0, 1, 2, 1, 2, 0, 0],
        arch2_skill_summary: "雷球与火球均衡升级",
        arch2_targets: &["item_mjollnir", "item_greater_crit", "item_bloodthorn", "item_hurricane_pike"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_marci",
        fallback_id: 136,
        zh_name: "玛西",
        default_unlocked: false,
        aura_tags: &["吸血", "攻击力"],
        role_dims: [0.75, 0.72, 0.95, 0.70],
        short_reason: "吸血增伤输出",
        arch1_id: "marci_unleash",
        arch1_zh: "怒拳吸血输出",
        arch1_desc: "近身连击爆发",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_greater_crit", "item_satanic", "item_basher", "item_assault"],
        arch2_id: "marci_sidekick",
        arch2_zh: "团队吸血辅助",
        arch2_desc: "提供吸血与攻击力",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_vladmir", "item_crimson_guard", "item_assault", "item_heart"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_arc_warden",
        fallback_id: 113,
        zh_name: "天穹守望者",
        default_unlocked: false,
        aura_tags: &["攻速", "闪避"],
        role_dims: [0.30, 0.90, 0.96, 0.60],
        short_reason: "双倍火力输出",
        arch1_id: "arc_double_crit",
        arch1_zh: "分身双倍暴击",
        arch1_desc: "双磁场高额输出",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_mjollnir", "item_greater_crit", "item_butterfly", "item_bloodthorn"],
        arch2_id: "arc_spark_magic",
        arch2_zh: "双倍幽魂法伤",
        arch2_desc: "远程幽魂持续清场",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_ethereal_blade", "item_kaya_and_sange", "item_ultimate_scepter"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_dazzle",
        fallback_id: 50,
        zh_name: "戴泽",
        default_unlocked: true,
        aura_tags: &["减甲", "防御"],
        role_dims: [0.40, 0.68, 0.55, 0.98],
        short_reason: "薄葬治疗减甲",
        arch1_id: "dazzle_grave_heal",
        arch1_zh: "薄葬治疗辅助",
        arch1_desc: "薄葬治疗与减甲",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_guardian_greaves", "item_octarine_core", "item_pipe", "item_holy_locket"],
        arch2_id: "dazzle_poison_dps",
        arch2_zh: "剧毒减甲输出",
        arch2_desc: "持续减速破甲",
        arch2_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch2_targets: &["item_ultimate_scepter", "item_desolator", "item_octarine_core", "item_hurricane_pike"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_spirit_breaker",
        fallback_id: 71,
        zh_name: "裂魂人",
        default_unlocked: false,
        aura_tags: &["移速"],
        role_dims: [0.92, 0.78, 0.72, 0.88],
        short_reason: "冲撞前排控制",
        arch1_id: "sb_charge_tank",
        arch1_zh: "冲撞控制前排",
        arch1_desc: "高频重击范围控制",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_crimson_guard", "item_heart", "item_shivas_guard"],
        arch2_id: "sb_bash_carry",
        arch2_zh: "攻速重击输出",
        arch2_desc: "高移速暴击输出",
        arch2_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch2_targets: &["item_silver_edge", "item_assault", "item_greater_crit", "item_satanic"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_ursa",
        fallback_id: 70,
        zh_name: "熊战士",
        default_unlocked: false,
        aura_tags: &["减伤"],
        role_dims: [0.82, 0.65, 0.98, 0.45],
        short_reason: "单体爆发核心",
        arch1_id: "ursa_fury_boss",
        arch1_zh: "怒意叠伤输出",
        arch1_desc: "叠层爆发输出",
        arch1_skill_order: &[2, 1, 2, 0, 2, 3, 2, 1, 1, 1, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 E · 次选 W · 终极技能优先",
        arch1_targets: &["item_bfury", "item_satanic", "item_greater_crit", "item_ultimate_scepter"],
        arch2_id: "ursa_enrage_tank",
        arch2_zh: "激怒减伤前排",
        arch2_desc: "高额减伤前排承伤",
        arch2_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_heart", "item_satanic", "item_assault"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_oracle",
        fallback_id: 111,
        zh_name: "神谕者",
        default_unlocked: false,
        aura_tags: &["防御", "回血"],
        role_dims: [0.30, 0.65, 0.55, 0.98],
        short_reason: "治疗驱散辅助",
        arch1_id: "oracle_savior",
        arch1_zh: "虚妄治疗辅助",
        arch1_desc: "驱散免死团队治疗",
        arch1_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch1_targets: &["item_holy_locket", "item_guardian_greaves", "item_octarine_core", "item_pipe"],
        arch2_id: "oracle_flames",
        arch2_zh: "涤罪法术爆发",
        arch2_desc: "高频法术爆发治疗",
        arch2_skill_order: &[2, 0, 2, 0, 2, 3, 2, 0, 0, 1, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_ethereal_blade", "item_ultimate_scepter"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_keeper_of_the_light",
        fallback_id: 90,
        zh_name: "光之守卫",
        default_unlocked: false,
        aura_tags: &["回蓝", "减冷却"],
        role_dims: [0.25, 0.92, 0.60, 0.90],
        short_reason: "回蓝减冷清兵",
        arch1_id: "kotl_chakra",
        arch1_zh: "查克拉法术辅助",
        arch1_desc: "全队回蓝范围清兵",
        arch1_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_kaya_and_sange", "item_shivas_guard", "item_guardian_greaves"],
        arch2_id: "kotl_wisp",
        arch2_zh: "灵光团战控制",
        arch2_desc: "终极技能群体控制",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_ultimate_scepter", "item_refresher", "item_pipe", "item_octarine_core"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_windrunner",
        fallback_id: 21,
        zh_name: "风行者",
        default_unlocked: true,
        aura_tags: &["移速"],
        role_dims: [0.45, 0.80, 0.94, 0.72],
        short_reason: "高频连射输出",
        arch1_id: "wr_focus_fire",
        arch1_zh: "集中火力输出",
        arch1_desc: "移动连射输出",
        arch1_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch1_targets: &["item_mjollnir", "item_greater_crit", "item_satanic", "item_bloodthorn"],
        arch2_id: "wr_powershot",
        arch2_zh: "强力击穿刺",
        arch2_desc: "远程穿刺清兵",
        arch2_skill_order: &[1, 0, 1, 2, 1, 3, 1, 0, 0, 0, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 W · 次选 Q · 终极技能优先",
        arch2_targets: &["item_octarine_core", "item_kaya_and_sange", "item_hurricane_pike", "item_ultimate_scepter"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_mars",
        fallback_id: 129,
        zh_name: "玛尔斯",
        default_unlocked: true,
        aura_tags: &["护甲", "减伤"],
        role_dims: [0.95, 0.82, 0.72, 0.88],
        short_reason: "护盾承伤前排",
        arch1_id: "mars_bulwark_tank",
        arch1_zh: "护身盾前排",
        arch1_desc: "前排减伤与控制",
        arch1_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch1_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch1_targets: &["item_crimson_guard", "item_heart", "item_shivas_guard", "item_assault"],
        arch2_id: "mars_rebuke_crit",
        arch2_zh: "神之谴责暴击",
        arch2_desc: "高额暴击范围清场",
        arch2_skill_order: &[1, 0, 1, 2, 1, 3, 1, 0, 0, 0, 2, 3, 2, 2, 3],
        arch2_skill_summary: "优先 W · 次选 Q · 终极技能优先",
        arch2_targets: &["item_desolator", "item_greater_crit", "item_satanic", "item_octarine_core"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_dawnbreaker",
        fallback_id: 135,
        zh_name: "破晓辰星",
        default_unlocked: true,
        aura_tags: &["回血", "护甲"],
        role_dims: [0.90, 0.86, 0.78, 0.86],
        short_reason: "前排治疗清兵",
        arch1_id: "db_starbreaker",
        arch1_zh: "星破暴击续航",
        arch1_desc: "范围治疗与清场",
        arch1_skill_order: &[0, 2, 0, 1, 0, 3, 0, 2, 2, 2, 1, 3, 1, 1, 3],
        arch1_skill_summary: "优先 Q · 次选 E · 终极技能优先",
        arch1_targets: &["item_desolator", "item_greater_crit", "item_satanic", "item_assault"],
        arch2_id: "db_solar_heal",
        arch2_zh: "天光团队治疗",
        arch2_desc: "全图支援团队治疗",
        arch2_skill_order: &[2, 0, 2, 1, 2, 3, 2, 0, 0, 0, 1, 3, 1, 1, 3],
        arch2_skill_summary: "优先 E · 次选 Q · 终极技能优先",
        arch2_targets: &["item_ultimate_scepter", "item_holy_locket", "item_octarine_core", "item_crimson_guard"],
    },
    RpgHeroZhMeta {
        npc: "npc_dota_hero_bex",
        fallback_id: 156,
        zh_name: "贝克斯",
        default_unlocked: false,
        aura_tags: &["法术增伤"],
        role_dims: [0.45, 0.88, 0.84, 0.70],
        short_reason: "高爆发法术输出",
        arch1_id: "bex_burst",
        arch1_zh: "法术范围爆发",
        arch1_desc: "高额范围与单体爆发",
        arch1_skill_order: &[0, 1, 0, 2, 0, 3, 0, 1, 1, 1, 2, 3, 2, 2, 3],
        arch1_skill_summary: "优先 Q · 次选 W · 终极技能优先",
        arch1_targets: &["item_octarine_core", "item_kaya_and_sange", "item_greater_crit", "item_satanic"],
        arch2_id: "bex_sustain",
        arch2_zh: "续航前排承伤",
        arch2_desc: "稳健生存持续输出",
        arch2_skill_order: &[1, 2, 1, 0, 1, 3, 1, 2, 2, 2, 0, 3, 0, 0, 3],
        arch2_skill_summary: "优先 W · 次选 E · 终极技能优先",
        arch2_targets: &["item_heart", "item_shivas_guard", "item_assault", "item_bloodstone"],
    },
];

pub fn lookup_hero_zh(npc: &str) -> Option<&'static RpgHeroZhMeta> {
    let lower = npc.trim().to_ascii_lowercase();
    RPG_HEROES_ZH.iter().find(|h| h.npc == lower)
}

/// Official Dota 2 Simplified Chinese ability names [Q, W, E, R] for all 31 Dark Carnival heroes.
pub fn ability_zh_names_for_hero(npc: &str) -> [&'static str; 4] {
    match npc.trim().to_ascii_lowercase().as_str() {
        "npc_dota_hero_legion_commander" => ["压倒性优势", "强攻", "勇气之霎", "决斗"],
        "npc_dota_hero_hoodwink" => ["爆栗出击", "野地奇袭", "密林奔走", "一箭穿心"],
        "npc_dota_hero_muerta" => ["弹无虚发", "唤魂", "神枪在手", "越界"],
        "npc_dota_hero_techies" => ["粘性炸弹", "活性电击", "爆破起飞", "感应地雷"],
        "npc_dota_hero_kez" => ["回音斩", "猛禽之舞", "流影刃", "无影斩"],
        "npc_dota_hero_venomancer" => ["瘴气", "毒刺", "瘟疫守卫", "剧毒新星"],
        "npc_dota_hero_largo" => ["战歌鼓舞", "回响律动", "欢庆节拍", "终章合唱"],
        "npc_dota_hero_snapfire" => ["电光石火", "电炎饼干", "霹雳铁手", "蜥蜴绝吻"],
        "npc_dota_hero_mirana" => ["群星风暴", "月神之箭", "跳跃", "月之暗面"],
        "npc_dota_hero_lina" => ["龙破斩", "光击阵", "炽魂", "神灭斩"],
        "npc_dota_hero_crystal_maiden" => ["冰霜新星", "冰封禁制", "奥术光环", "极寒领域"],
        "npc_dota_hero_sniper" => ["榴霰弹", "爆头", "瞄准", "暗杀"],
        "npc_dota_hero_shredder" => ["死亡旋风", "伐木锯链", "活性护甲", "锯齿飞轮"],
        "npc_dota_hero_gyrocopter" => ["火箭弹幕", "追踪导弹", "高射火炮", "召唤飞弹"],
        "npc_dota_hero_troll_warlord" => ["狂战士之怒", "旋风飞斧", "热血战魂", "战斗专注"],
        "npc_dota_hero_kunkka" => ["洪流", "潮汐使者", "标记", "幽灵船"],
        "npc_dota_hero_dark_seer" => ["真空", "离子外壳", "奔腾", "复制之墙"],
        "npc_dota_hero_axe" => ["狂战士之吼", "战斗饥渴", "反击螺旋", "淘汰之刃"],
        "npc_dota_hero_void_spirit" => ["残阴", "异化", "共鸣脉冲", "太虚之径"],
        "npc_dota_hero_invoker" => ["冰", "雷", "火", "元素祈唤"],
        "npc_dota_hero_marci" => ["过肩摔", "回身踢", "健体术", "怒拳破"],
        "npc_dota_hero_arc_warden" => ["乱流", "磁场", "闪光幽魂", "风暴双雄"],
        "npc_dota_hero_dazzle" => ["剧毒之触", "薄葬", "暗影波", "邪能"],
        "npc_dota_hero_spirit_breaker" => ["暗影冲刺", "威吓", "巨力重击", "幽冥一击"],
        "npc_dota_hero_ursa" => ["震撼大地", "超强力量", "怒意狂击", "激怒"],
        "npc_dota_hero_oracle" => ["气运之末", "命运敕令", "涤罪之焰", "虚妄之诺"],
        "npc_dota_hero_keeper_of_the_light" => ["冲击波", "致盲之光", "查克拉魔法", "灵魂形态"],
        "npc_dota_hero_windrunner" => ["束缚击", "强力击", "风行", "集中火力"],
        "npc_dota_hero_mars" => ["战神迅矛", "神之谴责", "护身甲盾", "热血竞技场"],
        "npc_dota_hero_dawnbreaker" => ["星破天惊", "上界重锤", "熠熠生辉", "天光现世"],
        "npc_dota_hero_bex" => ["奇境魔弹", "彩带束缚", "幻影步伐", "盛大谢幕"],
        _ => ["主技能", "副技能", "三技能", "终极技能"],
    }
}

/// Official Dota 2 / Dark Carnival ability IDs [Q, W, E, R] matching `ability_zh_names_for_hero`
/// for all 31 Dark Carnival heroes (used to fetch Valve CDN / MIT highestop ability icons).
pub fn ability_icon_names_for_hero(npc: &str) -> [&'static str; 4] {
    match npc.trim().to_ascii_lowercase().as_str() {
        "npc_dota_hero_legion_commander" => [
            "legion_commander_overwhelming_odds",
            "legion_commander_press_the_attack",
            "legion_commander_moment_of_courage",
            "legion_commander_duel",
        ],
        "npc_dota_hero_hoodwink" => [
            "hoodwink_acorn_shot",
            "hoodwink_bushwhack",
            "hoodwink_scurry",
            "hoodwink_sharpshooter",
        ],
        "npc_dota_hero_muerta" => [
            "muerta_dead_shot",
            "muerta_the_calling",
            "muerta_gunslinger",
            "muerta_pierce_the_veil",
        ],
        "npc_dota_hero_techies" => [
            "techies_sticky_bomb",
            "techies_reactive_tazer",
            "techies_suicide",
            "techies_land_mines",
        ],
        "npc_dota_hero_kez" => [
            "kez_echo_slash",
            "kez_raptor_dance",
            "kez_kazurai_katana",
            "kez_ravens_veil",
        ],
        "npc_dota_hero_venomancer" => [
            "venomancer_venomous_gale",
            "venomancer_poison_sting",
            "venomancer_plague_ward",
            "venomancer_noxious_plague",
        ],
        "npc_dota_hero_largo" => [
            "largo_dc_catchy_lick",
            "largo_frogstomp",
            "largo_croak_of_genius",
            "largo_amphibian_rhapsody",
        ],
        "npc_dota_hero_snapfire" => [
            "snapfire_scatterblast",
            "snapfire_lil_shredder",
            "snapfire_mortimer_kisses",
            "snapfire_firesnap_cookie",
        ],
        "npc_dota_hero_mirana" => [
            "mirana_starfall",
            "mirana_arrow",
            "mirana_leap",
            "mirana_invis",
        ],
        "npc_dota_hero_lina" => [
            "lina_dragon_slave",
            "lina_light_strike_array",
            "lina_fiery_soul",
            "lina_laguna_blade",
        ],
        "npc_dota_hero_crystal_maiden" => [
            "crystal_maiden_crystal_nova",
            "crystal_maiden_frostbite",
            "crystal_maiden_brilliance_aura",
            "crystal_maiden_freezing_field",
        ],
        "npc_dota_hero_sniper" => [
            "sniper_shrapnel",
            "sniper_headshot",
            "sniper_take_aim",
            "sniper_assassinate",
        ],
        "npc_dota_hero_shredder" => [
            "shredder_whirling_death",
            "shredder_timber_chain",
            "shredder_reactive_armor",
            "shredder_chakram",
        ],
        "npc_dota_hero_gyrocopter" => [
            "gyrocopter_rocket_barrage",
            "gyrocopter_homing_missile",
            "gyrocopter_flak_cannon",
            "gyrocopter_call_down",
        ],
        "npc_dota_hero_troll_warlord" => [
            "troll_warlord_berserkers_rage",
            "troll_warlord_whirling_axes_ranged",
            "troll_warlord_fervor",
            "troll_warlord_battle_trance",
        ],
        "npc_dota_hero_kunkka" => [
            "kunkka_torrent",
            "kunkka_tidebringer",
            "kunkka_x_marks_the_spot",
            "kunkka_ghostship",
        ],
        "npc_dota_hero_dark_seer" => [
            "dark_seer_vacuum",
            "dark_seer_ion_shell",
            "dark_seer_surge",
            "dark_seer_wall_of_replica",
        ],
        "npc_dota_hero_axe" => [
            "axe_berserkers_call",
            "axe_battle_hunger",
            "axe_counter_helix",
            "axe_culling_blade",
        ],
        "npc_dota_hero_void_spirit" => [
            "void_spirit_aether_remnant",
            "void_spirit_dissimilate",
            "void_spirit_resonant_pulse",
            "void_spirit_astral_step",
        ],
        "npc_dota_hero_invoker" => [
            "invoker_quas",
            "invoker_wex",
            "invoker_exort",
            "invoker_invoke",
        ],
        "npc_dota_hero_marci" => [
            "marci_grapple",
            "marci_companion_run",
            "marci_guardian",
            "marci_unleash",
        ],
        "npc_dota_hero_arc_warden" => [
            "arc_warden_flux",
            "arc_warden_magnetic_field",
            "arc_warden_spark_wraith",
            "arc_warden_tempest_double",
        ],
        "npc_dota_hero_dazzle" => [
            "dazzle_poison_touch",
            "dazzle_shallow_grave",
            "dazzle_shadow_wave",
            "dazzle_nothl_projection",
        ],
        "npc_dota_hero_spirit_breaker" => [
            "spirit_breaker_charge_of_darkness",
            "spirit_breaker_bulldoze",
            "spirit_breaker_greater_bash",
            "spirit_breaker_nether_strike",
        ],
        "npc_dota_hero_ursa" => [
            "ursa_earthshock",
            "ursa_overpower",
            "ursa_fury_swipes",
            "ursa_enrage",
        ],
        "npc_dota_hero_oracle" => [
            "oracle_fortunes_end",
            "oracle_fates_edict",
            "oracle_purifying_flames",
            "oracle_false_promise",
        ],
        "npc_dota_hero_keeper_of_the_light" => [
            "keeper_of_the_light_illuminate",
            "keeper_of_the_light_blinding_light",
            "keeper_of_the_light_chakra_magic",
            "keeper_of_the_light_spirit_form",
        ],
        "npc_dota_hero_windrunner" => [
            "windrunner_shackleshot",
            "windrunner_powershot",
            "windrunner_windrun",
            "windrunner_focusfire",
        ],
        "npc_dota_hero_mars" => [
            "mars_spear",
            "mars_gods_rebuke",
            "mars_bulwark",
            "mars_arena_of_blood",
        ],
        "npc_dota_hero_dawnbreaker" => [
            "dawnbreaker_fire_wreath",
            "dawnbreaker_celestial_hammer",
            "dawnbreaker_luminosity",
            "dawnbreaker_solar_guardian",
        ],
        "npc_dota_hero_bex" => [
            "bex_eldritch_grasp",
            "bex_tendril",
            "bex_shriek",
            "bex_cosmic_horrors",
        ],
        _ => [
            "hoodwink_acorn_shot",
            "hoodwink_bushwhack",
            "hoodwink_scurry",
            "hoodwink_sharpshooter",
        ],
    }
}

/// Deterministic `ArchetypeProfile` classification for all 62 Dark Carnival archetypes (Spec §3.1).
pub fn classify_archetype_profile(
    npc: &str,
    arch_id: &str,
    targets: &[&str],
    role_dims: [f32; 4],
) -> ArchetypeProfile {
    match arch_id {
        "hoodwink_acorn"
        | "muerta_gunslinger"
        | "techies_rightclick"
        | "snap_shredder"
        | "mirana_leap_crit"
        | "lina_fiery_crit"
        | "sniper_crit_cannon"
        | "gyro_flak_crit"
        | "invoker_alacrity"
        | "arc_double_crit"
        | "wr_focus_fire" => ArchetypeProfile::RangedPhysical,
        "lc_duel_crit"
        | "kez_katana"
        | "kez_sai"
        | "largo_carry"
        | "troll_frenzy"
        | "troll_axes"
        | "kunkka_tidebringer"
        | "vs_crit_slash"
        | "marci_unleash"
        | "sb_bash_carry"
        | "ursa_fury_boss"
        | "mars_rebuke_crit"
        | "db_starbreaker" => ArchetypeProfile::MeleePhysical,
        "lc_thorn_tank"
        | "timber_bloodstone"
        | "timber_chakram"
        | "ds_wall_refresher"
        | "axe_helix_tank"
        | "axe_culling_carry"
        | "sb_charge_tank"
        | "ursa_enrage_tank"
        | "mars_bulwark_tank"
        | "bex_sustain" => ArchetypeProfile::FrontlineTank,
        "largo_support"
        | "cm_aura_guard"
        | "ds_shell_aura"
        | "marci_sidekick"
        | "dazzle_grave_heal"
        | "oracle_savior"
        | "db_solar_heal" => ArchetypeProfile::AuraSupport,
        "hoodwink_magic"
        | "muerta_veil_burst"
        | "techies_mines"
        | "veno_wards"
        | "veno_plague"
        | "snap_kisses"
        | "mirana_starstorm"
        | "lina_spell_nuke"
        | "cm_freezing_field"
        | "sniper_shrapnel"
        | "gyro_barrage"
        | "kunkka_torrent"
        | "vs_spell_shield"
        | "invoker_exort_burst"
        | "arc_spark_magic"
        | "dazzle_poison_dps"
        | "oracle_flames"
        | "kotl_chakra"
        | "kotl_wisp"
        | "wr_powershot"
        | "bex_burst" => ArchetypeProfile::SpellBurst,
        _ => {
            if role_dims[0] >= 0.85 {
                ArchetypeProfile::FrontlineTank
            } else if role_dims[3] >= 0.88 {
                ArchetypeProfile::AuraSupport
            } else if targets.iter().any(|t| *t == "item_octarine_core" || *t == "item_ethereal_blade") {
                ArchetypeProfile::SpellBurst
            } else if npc.contains("sniper") || npc.contains("hoodwink") || npc.contains("lina") {
                ArchetypeProfile::RangedPhysical
            } else {
                ArchetypeProfile::MeleePhysical
            }
        }
    }
}

/// Curated Chinese names & <= 8 char jargon-free tags for common Dota 2 items.
pub fn lookup_item_zh(item_id: &str) -> Option<(&'static str, &'static str)> {
    Some(match item_id {
        "item_greater_crit" => ("代达罗斯之殇", "核心暴击"),
        "item_mjollnir" => ("雷神之锤", "清兵攻速"),
        "item_maelstrom" => ("漩涡", "连环清兵"),
        "item_satanic" => ("撒旦之邪力", "吸血防御"),
        "item_assault" => ("强袭胸甲", "加甲破甲"),
        "item_blade_mail" => ("刃甲", "反伤承伤"),
        "item_heart" => ("恐鳌之心", "血量续航"),
        "item_crimson_guard" => ("赤红甲", "全队减伤"),
        "item_desolator" => ("黯灭", "破甲增伤"),
        "item_butterfly" => ("蝴蝶", "攻速闪避"),
        "item_octarine_core" => ("玲珑心", "缩减冷却"),
        "item_kaya_and_sange" => ("散慧对剑", "法伤抗性"),
        "item_yasha_and_kaya" => ("慧夜对剑", "法伤移速"),
        "item_sange_and_yasha" => ("散夜对剑", "属性续航"),
        "item_ethereal_blade" => ("虚灵之刃", "法术易伤"),
        "item_ultimate_scepter" => ("阿哈利姆神杖", "技能质变"),
        "item_revenants_brooch" => ("亡魂胸针", "魔法暴击"),
        "item_hurricane_pike" => ("飓风长戟", "射程位移"),
        "item_bloodthorn" => ("血棘", "必中增伤"),
        "item_refresher" => ("刷新球", "双倍大招"),
        "item_shivas_guard" => ("希瓦的守护", "护甲法伤"),
        "item_moon_shard" => ("银月之晶", "极限攻速"),
        "item_skadi" => ("斯嘉蒂之眼", "撑血减速"),
        "item_bloodstone" => ("血精石", "法术吸血"),
        "item_guardian_greaves" => ("卫士胫甲", "全队回血"),
        "item_pipe" => ("洞察烟斗", "全队魔抗"),
        "item_glimmer_cape" => ("微光披风", "救人隐身"),
        "item_bfury" => ("狂战斧", "近战清兵"),
        "item_silver_edge" => ("白银之锋", "破被动伤"),
        "item_basher" => ("碎颅锤", "普攻晕人"),
        "item_abyssal_blade" => ("深渊之刃", "控制承伤"),
        "item_vladmir" => ("弗拉迪米尔的祭品", "全队吸血"),
        "item_holy_locket" => ("圣洁吊坠", "强化治疗"),
        "item_black_king_bar" => ("黑皇杖", "免控防御"),
        "item_blink" => ("闪烁匕首", "位移先手"),
        "item_aeon_disk" => ("永恒之盘", "受击防御"),
        "item_aether_lens" => ("以太透镜", "施法距离"),
        "item_kaya" => ("慧光", "法术增伤"),
        "item_sange" => ("散华", "撑血续航"),
        "item_yasha" => ("夜叉", "攻速移速"),
        "item_hyperstone" => ("振奋宝石", "攻速散件"),
        "item_demon_edge" => ("恶魔刀锋", "攻击散件"),
        "item_crystalys" => ("水晶剑", "过渡暴击"),
        "item_mystic_staff" => ("神秘法杖", "高阶法伤"),
        "item_reaver" => ("掠夺者之斧", "高阶撑血"),
        "item_eagle" => ("鹰歌弓", "高阶攻速"),
        "item_sacred_relic" => ("圣者遗物", "高阶攻击"),
        "item_platemail" => ("板甲", "高额护甲"),
        "item_energy_booster" => ("能量之球", "回蓝配件"),
        "item_vitality_booster" => ("活力之球", "血量配件"),
        "item_point_booster" => ("精气之球", "双维配件"),
        "item_void_stone" => ("虚无宝石", "回蓝续航"),
        "item_staff_of_wizardry" => ("魔力法杖", "法伤配件"),
        "item_ogre_axe" => ("食人魔之斧", "力量配件"),
        "item_blade_of_alacrity" => ("欢欣之刃", "敏捷配件"),
        "item_mithril_hammer" => ("秘银锤", "攻击配件"),
        "item_broadsword" => ("阔剑", "攻击散件"),
        "item_claymore" => ("大剑", "攻击散件"),
        "item_javelin" => ("标枪", "额外伤害"),
        "item_blight_stone" => ("枯萎之珠", "破甲散件"),
        "item_lifesteal" => ("吸血面具", "普攻吸血"),
        "item_ring_of_health" => ("治疗指环", "回血散件"),
        "item_boots" => ("速度之靴", "移速基础"),
        "item_power_treads" => ("动力鞋", "属性攻速"),
        "item_arcane_boots" => ("奥术鞋", "全队回蓝"),
        "item_phase_boots" => ("相位鞋", "移速护甲"),
        "item_tranquil_boots" => ("静谧之鞋", "脱战回血"),
        "item_sheepstick" => ("邪恶镰刀", "变羊强控"),
        "item_orchid" => ("紫怨", "沉默增伤"),
        "item_monkey_king_bar" => ("金箍棒", "必中输出"),
        "item_radiance" => ("辉耀", "范围灼烧"),
        "item_manta" => ("幻影斧", "分身解控"),
        "item_dragon_lance" => ("魔龙枪", "增加射程"),
        "item_force_staff" => ("原力法杖", "位移防御"),
        "item_lotus_orb" => ("清莲宝珠", "反弹解控"),
        "item_solar_crest" => ("炎阳纹章", "加盾护甲"),
        "item_rod_of_atos" => ("阿托斯之棍", "远程缠绕"),
        "item_gungir" => ("缚灵索", "群控清兵"),
        "item_witch_blade" => ("巫师之刃", "法球减速"),
        "item_devastator" => ("圣斧", "法术减抗"),
        "item_disperser" => ("散魂剑", "解控加速"),
        "item_harpoon" => ("鱼叉", "突进连击"),
        "item_phylactery" => ("灵匣", "技能附伤"),
        "item_angels_demise" => ("绝灭神匣", "技能暴击"),
        "item_cyclone" => ("Eul的神圣法杖", "吹风防御"),
        "item_wind_waker" => ("风之杖", "吹风位移"),
        "item_invis_sword" => ("影刃", "隐身先手"),
        "item_magic_wand" => ("魔棒", "瞬间回复"),
        "item_dagon" => ("达贡 1 级", "单体爆发"),
        "item_dagon_2" => ("达贡 2 级", "单体爆发"),
        "item_dagon_3" => ("达贡 3 级", "高额爆发"),
        "item_dagon_4" => ("达贡 4 级", "高额爆发"),
        "item_dagon_5" => ("达贡 5 级", "极限爆发"),
        // All 28 Dark Carnival Antiques with differentiated names & informative <= 8 char tags
        "item_dc_apex" => ("极", "全属性极"),
        "item_dc_arcanists_armor" => ("秘术师铠甲", "全队护甲"),
        "item_dc_ballista" => ("弩炮", "超远击退"),
        "item_dc_devils_will" => ("魔鬼意志", "残血爆发"),
        "item_dc_elven_tunic" => ("精灵外衣", "攻速闪避"),
        "item_dc_force_boots" => ("原力鞋", "解控推进"),
        "item_dc_giants_ring" => ("巨人之戒", "撑血踩踏"),
        "item_dc_havoc_hammer" => ("浩劫巨锤", "力量震退"),
        "item_dc_khanda" => ("绝刃", "技能暴击"),
        "item_dc_minotaur_horn" => ("恶牛角", "免控抗秒"),
        "item_dc_paladin_sword" => ("骑士剑", "吸血增伤"),
        "item_dc_penta_edged_sword" => ("五锋长剑", "全能攻速"),
        "item_dc_princes_knife" => ("亲王短刀", "普攻变蛙"),
        "item_dc_spell_prism" => ("法术棱镜", "缩减冷却"),
        "item_dc_telescope" => ("望远镜", "全队射程"),
        "item_dc_timeless_relic" => ("永恒遗物", "法伤延控"),
        "item_dc_trickster_cloak" => ("欺诈师斗篷", "隐身魔抗"),
        "item_dc_trident" => ("三叉戟", "三剑合一"),
        "item_dc_vermillion_robe" => ("朱红长袍", "残血反爆"),
        "item_dc_vindicators_axe" => ("正义之斧", "反伤护甲"),
        "item_necronomicon" => ("死灵书 1 级", "召唤清兵"),
        "item_necronomicon_2" => ("死灵书 2 级", "召唤推线"),
        "item_necronomicon_3" => ("死灵书 3 级", "召唤破隐"),
        "item_necronomicon_4" => ("冥灵书 4 级", "高阶召唤"),
        "item_slippers_of_the_abyss" => ("深渊便鞋", "移速突进"),
        "item_treads_of_ermacor" => ("艾莫克之鞋", "全属性鞋"),
        "item_wand_of_the_brine" => ("苍洋魔杖", "强力驱散"),
        "item_watchers_gaze" => ("守卫之眼", "范围石化"),
        _ => return None,
    })
}

/// Sanitize any upstream string so it strictly satisfies `copy_lint`:
/// strips forbidden punctuation (`—`, `--`, `;`, `；`) and forbidden English jargon/engineering tokens.
pub fn sanitize_visible_name(raw: &str, fallback: &str) -> String {
    let mut s = raw
        .replace('—', " ")
        .replace("--", " ")
        .replace(';', " ")
        .replace('；', " ")
        .replace('\n', " ")
        .replace('\r', " ")
        .replace("置信度", "准确度");

    // Strip any forbidden ASCII whole-word tokens if present
    let lower = s.to_ascii_lowercase();
    for &tok in FORBIDDEN_ASCII_TOKENS {
        if lower.contains(tok) {
            // Simple token-level filter on whitespace/punctuation segments
            let mut cleaned = String::with_capacity(s.len());
            let mut cur = String::new();
            for ch in s.chars() {
                if ch.is_ascii_alphanumeric() {
                    cur.push(ch);
                } else {
                    if !cur.is_empty() {
                        if !FORBIDDEN_ASCII_TOKENS.contains(&cur.to_ascii_lowercase().as_str()) {
                            cleaned.push_str(&cur);
                        }
                        cur.clear();
                    }
                    cleaned.push(ch);
                }
            }
            if !cur.is_empty() && !FORBIDDEN_ASCII_TOKENS.contains(&cur.to_ascii_lowercase().as_str())
            {
                cleaned.push_str(&cur);
            }
            s = cleaned;
            break;
        }
    }

    for &sub in FORBIDDEN_SUBSTRINGS {
        s = s.replace(sub, " ");
    }

    let trimmed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed
    }
}

/// Truncate & sanitize a short tag to strictly `<= 8` Unicode characters.
pub fn sanitize_short_tag(raw: &str, fallback: &str) -> String {
    let cleaned = sanitize_visible_name(raw, fallback);
    let compact: String = cleaned.chars().filter(|c| !c.is_whitespace()).take(8).collect();
    if compact.is_empty() {
        fallback.chars().take(8).collect()
    } else {
        compact
    }
}

/// Classify a souvenir's real effect description into a concise, jargon-free Chinese short tag (<= 8 chars).
pub fn classify_souvenir_short_tag(
    id: &str,
    name_zh: &str,
    desc_zh: &str,
    desc_en: &str,
) -> &'static str {
    let zh = format!("{name_zh} {desc_zh}");
    let en = format!("{} {}", id.to_ascii_lowercase(), desc_en.to_ascii_lowercase());

    // Ordered from most distinctive combat mechanics to general attributes
    if zh.contains("弹跳") || zh.contains("弹射") || en.contains("bounce") || en.contains("glaive") {
        "普攻弹射"
    } else if zh.contains("溅射") || zh.contains("分裂") || en.contains("splash") || en.contains("cleave") {
        "范围溅射"
    } else if zh.contains("额外攻击")
        || zh.contains("额外目标")
        || zh.contains("炮台")
        || zh.contains("机枪")
        || en.contains("split shot")
        || en.contains("extra attack")
        || en.contains("turret")
    {
        "额外连射"
    } else if zh.contains("暴击") || zh.contains("致命一击") || en.contains("critical") || en.contains("crit") {
        "暴击增伤"
    } else if zh.contains("护盾")
        || zh.contains("格挡")
        || zh.contains("无敌")
        || zh.contains("免死")
        || en.contains("shield")
        || en.contains("barrier")
    {
        "防御护盾"
    } else if zh.contains("吸血") || zh.contains("流血") || en.contains("lifesteal") || en.contains("bleed") {
        "吸血流血"
    } else if zh.contains("护甲降低")
        || zh.contains("降低护甲")
        || zh.contains("减甲")
        || zh.contains("破甲")
        || zh.contains("魔抗降低")
        || en.contains("armor reduction")
        || en.contains("minus armor")
    {
        "减甲破防"
    } else if zh.contains("刷新")
        || zh.contains("冷却")
        || zh.contains("再次施放")
        || en.contains("cooldown")
        || en.contains("refresh")
    {
        "技能连发"
    } else if zh.contains("回蓝")
        || zh.contains("魔法恢复")
        || zh.contains("恢复魔法")
        || zh.contains("法力")
        || en.contains("mana")
    {
        "回蓝续航"
    } else if zh.contains("召唤")
        || zh.contains("幻象")
        || zh.contains("分身")
        || zh.contains("傀儡")
        || zh.contains("守卫")
        || en.contains("summon")
        || en.contains("illusion")
    {
        "召唤助战"
    } else if zh.contains("眩晕")
        || zh.contains("缠绕")
        || zh.contains("沉默")
        || zh.contains("恐惧")
        || zh.contains("冻结")
        || zh.contains("禁锢")
        || en.contains("stun")
        || en.contains("root")
        || en.contains("silence")
    {
        "控场限制"
    } else if zh.contains("金币") || zh.contains("商店") || zh.contains("赏金") || en.contains("gold") {
        "经济发育"
    } else if zh.contains("反伤")
        || zh.contains("反弹")
        || zh.contains("减伤")
        || zh.contains("状态抗性")
        || zh.contains("闪避")
        || en.contains("damage reduction")
        || en.contains("evasion")
    {
        "承伤减免"
    } else if zh.contains("技能伤害")
        || zh.contains("魔法伤害")
        || zh.contains("纯粹伤害")
        || zh.contains("法术")
        || en.contains("magic damage")
        || en.contains("pure damage")
        || en.contains("spell")
    {
        "法术增伤"
    } else if zh.contains("攻击速度") || zh.contains("攻速") || en.contains("attack speed") {
        "极速攻速"
    } else if zh.contains("移动速度")
        || zh.contains("移速")
        || zh.contains("闪烁")
        || zh.contains("冲刺")
        || en.contains("movement speed")
    {
        "机动拉扯"
    } else if zh.contains("治疗")
        || zh.contains("生命恢复")
        || zh.contains("回复生命")
        || zh.contains("最大生命")
        || en.contains("heal")
        || en.contains("health")
    {
        "回血续航"
    } else if zh.contains("减速") || zh.contains("剧毒") || zh.contains("灼烧") || en.contains("burn") {
        "持续灼烧"
    } else if zh.contains("护甲") || zh.contains("魔抗") || en.contains("armor") {
        "护甲防御"
    } else if zh.contains("攻击力")
        || zh.contains("攻击距离")
        || zh.contains("攻击")
        || zh.contains("伤害")
        || en.contains("damage")
    {
        "普攻增伤"
    } else {
        "综合增益"
    }
}

/// Build a concise, unambiguous Chinese suffix for an ability/item affix from its stat label & key.
pub fn affix_stat_suffix(stat_label_zh: &str, stat_key: &str, affix_id: &str) -> String {
    let cleaned_label = stat_label_zh
        .trim()
        .trim_end_matches(&[':', '：', '%', ' '][..])
        .trim_start_matches(&['+', '-', ' '][..])
        .trim();

    let key_lower = stat_key.to_ascii_lowercase();
    let id_lower = affix_id.to_ascii_lowercase();

    // Exact/concise semantic mapping for the most common Dota 2 ability stats
    let mapped = if cleaned_label.contains("弹射") || key_lower.contains("bounce") {
        Some("弹射")
    } else if cleaned_label.contains("额外等级")
        || key_lower.contains("additional_levels")
        || id_lower.ends_with("_level")
    {
        Some("升阶")
    } else if cleaned_label.contains("冷却") || key_lower.contains("cooldown") {
        Some("减冷却")
    } else if cleaned_label.contains("充能")
        || cleaned_label.contains("能量点数")
        || key_lower.contains("charge")
    {
        Some("充能")
    } else if cleaned_label.contains("作用范围")
        || cleaned_label.contains("范围")
        || cleaned_label.contains("半径")
        || key_lower.contains("radius")
        || key_lower.contains("width")
    {
        Some("范围")
    } else if cleaned_label.contains("持续时间") || key_lower.contains("duration") {
        Some("持续")
    } else if cleaned_label.contains("施法距离")
        || cleaned_label.contains("距离")
        || key_lower.contains("range")
        || key_lower.contains("distance")
    {
        Some("距离")
    } else if cleaned_label.contains("移动速度") || key_lower.contains("move") {
        Some("移速")
    } else if cleaned_label.contains("攻击速度") || key_lower.contains("attack_speed") {
        Some("攻速")
    } else if cleaned_label.contains("暴击") || key_lower.contains("crit") {
        Some("暴击")
    } else if cleaned_label.contains("吸血") || key_lower.contains("lifesteal") {
        Some("吸血")
    } else if cleaned_label.contains("治疗")
        || cleaned_label.contains("生命恢复")
        || key_lower.contains("heal")
        || key_lower.contains("regen")
    {
        Some("回血")
    } else if cleaned_label.contains("护盾") || key_lower.contains("shield") || key_lower.contains("barrier") {
        Some("护盾")
    } else if cleaned_label.contains("护甲") || key_lower.contains("armor") {
        Some("护甲")
    } else if cleaned_label.contains("眩晕") || key_lower.contains("stun") {
        Some("眩晕")
    } else if cleaned_label.contains("减速") || key_lower.contains("slow") {
        Some("减速")
    } else if cleaned_label.contains("次数")
        || cleaned_label.contains("数量")
        || cleaned_label.contains("目标")
        || key_lower.contains("count")
        || key_lower.contains("targets")
    {
        Some("次数")
    } else if cleaned_label.contains("魔法消耗") || key_lower.contains("mana") {
        Some("省蓝")
    } else if cleaned_label.contains("伤害") || key_lower.contains("damage") {
        Some("增伤")
    } else if cleaned_label.contains("速度") || key_lower.contains("speed") {
        Some("提速")
    } else if cleaned_label.contains("生命") || key_lower.contains("health") || key_lower.contains("hp") {
        Some("生命")
    } else if cleaned_label.contains("几率") || cleaned_label.contains("概率") || key_lower.contains("chance") {
        Some("触发率")
    } else {
        None
    };

    if let Some(m) = mapped {
        return m.to_string();
    }

    if !cleaned_label.is_empty() {
        let san = sanitize_visible_name(cleaned_label, "强化");
        let compact: String = san.chars().filter(|c| !c.is_whitespace()).take(6).collect();
        if !compact.is_empty() {
            return compact;
        }
    }
    "强化".to_string()
}

/// Format an unambiguous affix display name: `<target_zh>·<suffix>`.
pub fn format_affix_zh_name(
    raw_name: &str,
    stat_label_zh: &str,
    stat_key: &str,
    affix_id: &str,
) -> String {
    let base = sanitize_visible_name(raw_name, "技能强化");
    let suffix = affix_stat_suffix(stat_label_zh, stat_key, affix_id);
    if base.contains('·') || base.ends_with(&suffix) {
        base
    } else {
        format!("{base}·{suffix}")
    }
}

/// Classify an affix into a concise <= 8 char Chinese short tag.
pub fn classify_affix_short_tag(stat_label_zh: &str, stat_key: &str, affix_id: &str) -> &'static str {
    let suffix = affix_stat_suffix(stat_label_zh, stat_key, affix_id);
    match suffix.as_str() {
        "弹射" => "普攻弹射",
        "升阶" => "技能升阶",
        "减冷却" => "缩减冷却",
        "充能" => "增加充能",
        "范围" => "扩大范围",
        "持续" => "延长持续",
        "距离" => "增加距离",
        "移速" => "提升移速",
        "攻速" => "提升攻速",
        "暴击" => "暴击增伤",
        "吸血" => "吸血续航",
        "回血" => "回血续航",
        "护盾" => "防御护盾",
        "护甲" => "护甲防御",
        "眩晕" => "延长控场",
        "减速" => "强力减速",
        "次数" => "增加次数",
        "省蓝" => "降低耗蓝",
        "增伤" => "技能增伤",
        "提速" => "弹道提速",
        "生命" => "提升血量",
        "触发率" => "提高触发",
        _ => "技能强化",
    }
}
