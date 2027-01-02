use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dbt::core::atlas::{encode_atlas, PortraitAtlas};
use dbt::core::midway::data::{
    Archetype, AuraGroup, ItemCategory, ItemStats, MidwayAffix, MidwayData, MidwayHero,
    MidwayItem, MidwaySouvenir, OverlapGroup, RECIPE_SCROLL_ICON_ID,
};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use serde_json::Value;

const WIKI_ICON_BASE: &str = "https://midway-of-madness-wiki.pages.dev/";
const STEAM_ITEM_CDN: &str = "https://cdn.cloudflare.steamstatic.com/apps/dota2/images/dota_react/items/";

/// Complete 199-item hand-curated plain-Chinese one-liner catalog (10-22 chars, zero blank, zero cryptic 6-char tags).
fn plain_blurb_zh(id: &str) -> Option<&'static str> {
    let s = match id {
        // Specials (16)
        "item_dark_carnival_scroll_of_aghanim" => "消耗后3关内白嫖阿哈利姆魔晶效果",
        "item_dark_carnival_tome_of_aghanim" => "消耗后3关内白嫖阿哈利姆神杖效果",
        "item_dark_carnival_unwavering_condition" => "血量锁死1800上限，换取极高魔抗或特殊流派",
        "item_affix_gear_immortal" => "七阶不朽强化齿轮，极高阶稀有强化",
        "item_affix_gear_divine" => "六阶神圣强化齿轮，极高阶稀有强化",
        "item_affix_gear_ancient" => "五阶远古强化，需用升级工具把传说强化升上来",
        "item_affix_gear_eldritch" => "负面诡异诅咒词条，难度3起随机附在商品上",
        "item_dark_carnival_fragile_egg" => "受治疗减少25%且死后会碎，带到下个首领交任务",
        "item_dark_carnival_socket_tool_extract" => "把已镶嵌的强化完好无损拆回背包重新用",
        "item_affix_gear_common" => "一阶普通强化，前期便宜补属性或技能效果",
        "item_dark_carnival_socket_tool_cleanse" => "洗掉装备或强化上的红色诡异负面诅咒",
        "item_affix_gear_uncommon" => "二阶罕见强化，中前期提升技能或装备收益",
        "item_dark_carnival_socket_tool_upgrade" => "把指定强化的品质直接往上提一阶",
        "item_affix_gear_rare" => "三阶稀有强化，中后期大幅增强核心能力",
        "item_affix_gear_legendary" => "四阶传说强化，顶级高阶词条质变提升",
        "item_dark_carnival_socket_tool_duplicate" => "把身上最强的极品强化直接复制出一份",

        // Base & early components
        "item_quelling_blade" => "近战前期补伤害清小怪的便宜小斧头",
        "item_gauntlets" => "便宜加力量的基础小配件",
        "item_mantle" => "便宜加智力的基础小配件",
        "item_slippers" => "便宜加敏捷的基础小配件",
        "item_circlet" => "全属性+2的万金油合成小配件",
        "item_ring_of_protection" => "前期便宜补护甲的基础小戒指",
        "item_ring_of_regen" => "前期便宜补回血的基础小戒指",
        "item_sobi_mask" => "前期便宜补魔法恢复的基础小面罩",
        "item_wind_lace" => "便宜提移速，躲技能走位很顺手",
        "item_fluffy_hat" => "便宜直接加最大生命值的过渡小帽",
        "item_wizard_hat" => "便宜直接加最大魔法值的过渡小帽",
        "item_blight_stone" => "普通攻击减怪2点护甲，物理前期性价比极高",
        "item_orb_of_frost" => "普通攻击带减速还削怪回血，前期风筝好用",
        "item_orb_of_venom" => "普通攻击让怪持续掉血，前期补一点魔伤",
        "item_buckler" => "便宜给全队加护甲光环，承伤辅助都能带",
        "item_headdress" => "便宜给全队加回血光环，前期稳血好用",
        "item_ring_of_basilius" => "给全队加魔法恢复光环，魔法开局魔法充裕",
        "item_boots_of_elves" => "加敏捷的中阶属性配件",
        "item_belt_of_strength" => "加力量的中阶属性配件",
        "item_blades_of_attack" => "便宜直接加物理攻击力的基础配件",
        "item_crown" => "全属性都加的中阶合成配件",
        "item_gloves" => "前期直接提攻速的便宜手套",
        "item_robe" => "加智力的中阶施法属性配件",
        "item_shawl" => "便宜加魔抗的过渡披巾，防魔法敌人",
        "item_boots" => "基础移速鞋，早买早舒服，所有高级鞋底座",
        "item_chainmail" => "直接加护甲的性价比防具配件",
        "item_bracer" => "前期加血加攻加耐久，近战承伤极佳过渡",
        "item_null_talisman" => "前期加魔法值加魔法恢复加技能增强，魔法极佳过渡",
        "item_wraith_band" => "前期加攻速加护甲，物理英雄极佳过渡",
        "item_broom_handle" => "加攻击护甲和近战攻击距离，前期舒服",
        "item_dc_keen_optic" => "便宜加施法距离和魔法恢复，远程技能很舒服",
        "item_voodoo_mask" => "放技能就能吸血续航，施法前期必备小件",
        "item_ring_of_health" => "大幅提高生命回复，前期扛伤稳血配件",
        "item_void_stone" => "大幅提高魔法回复，高频放技能必备配件",
        "item_energy_booster" => "直接加最大魔法值，合成秘法鞋和血精石",
        "item_soul_ring" => "卖点血换魔法，前期魔法值不足英雄稳放技能",
        "item_dc_fairy_trinket" => "便宜加技能增强并略减耗魔，施法好过渡",
        "item_chasm_stone" => "扩大技能作用范围，范围伤害英雄非常顺手",
        "item_cloak" => "直接加魔法抗性，合成笛子与永恒之盘配件",
        "item_lifesteal" => "普通攻击吸血稳血线，物理前期最省心过渡件",
        "item_quarterstaff" => "同时加一点攻击和攻速的合成小件",
        "item_shadow_amulet" => "原地隐身避仇恨或保队友，合成微光披风",
        "item_dc_tranquil_boots" => "主动奶目标400血，平时加移速和回血",
        "item_splintmail" => "加护甲的中阶防具，物理减伤过渡配件",
        "item_helm_of_iron_will" => "同时加护甲和回血，承伤硬扛小怪很稳",
        "item_blade_of_alacrity" => "加10点敏捷的高阶属性配件",
        "item_blitz_knuckles" => "直接加大量攻速的物理配件",
        "item_broadsword" => "直接加攻击力的物理合成配件",
        "item_diadem" => "全属性+6的高阶万金油合成配件",
        "item_ogre_axe" => "加10点力量的高阶属性配件",
        "item_staff_of_wizardry" => "加10点智力的高阶属性配件",
        "item_vitality_booster" => "直接加250点生命值的耐久配件",
        "item_falcon_blade" => "前期加血加攻加魔法恢复，物理开局极佳过渡",
        "item_point_booster" => "同时加生命值和魔法值的高阶核心配件",
        "item_pavise" => "给队友套250点物理护盾，前期保人好用",
        "item_talisman_of_evasion" => "提供闪避几率，防高攻物理小怪配件",
        "item_claymore" => "加高额攻击力的物理大剑配件",
        "item_aghanims_shard" => "永久解锁英雄魔晶技能升级，性价比极高",
        "item_pers" => "同时提供高额回血与魔法恢复的合成件",
        "item_platemail" => "加10点高额护甲，合成希瓦强袭的核心件",
        "item_power_treads" => "切属性加攻速移速，物理通用性价比鞋",
        "item_phase_boots" => "加速穿人加护甲攻击，近战追怪走位很顺",
        "item_arcane_boots" => "主动给全队恢复150点魔法，施法和团队续航鞋",
        "item_ghost" => "变虚无4秒完全免疫物理攻击，保命神小件",
        "item_mithril_hammer" => "加高额攻击力，合成黑皇杖和黯灭的配件",
        "item_ancient_janggo" => "主动全队加攻速移速，团队前期冲锋好装",
        "item_oblivion_staff" => "加攻速魔法恢复智力的混合合成件",
        "item_pelt_of_the_old_wolf" => "加血量与护甲，承伤中期撑耐久的实用配件",
        "item_ring_of_tarrasque" => "提供高额回血和血量，耐久关键合成件",
        "item_tiara_of_selemene" => "提供极高魔法恢复速度，技能流不再魔法值不足",
        "item_vanguard" => "高几率直接格挡小怪普通攻击，承伤前期神装",
        "item_veil_of_discord" => "开主动让周围怪多吃8%技能伤害，魔法增伤",
        "item_mekansm" => "主动给全队瞬间回250血，团队保命奶装",
        "item_mask_of_madness" => "开狂热暴涨100攻速和吸血，但期间会沉默自己",
        "item_vampire_fangs" => "同时提供普通攻击吸血与技能吸血的续航好件",

        // Mid & Core normal items
        "item_lesser_crit" => "普通攻击30%几率160%暴击，代达罗斯之殇合成件",
        "item_dragon_lance" => "远程直接加攻击距离和敏捷血量，站位更安全",
        "item_hyperstone" => "直接加60点超高攻速的大件核心配件",
        "item_kaya" => "加技能伤害和魔法恢复，魔法核心三刀之一",
        "item_dc_quickening_charm" => "直接缩短所有技能和物品冷却，万金油神配件",
        "item_sange" => "加血加状态抗性和吸血增强，承伤核心三刀之一",
        "item_dc_vambrace" => "可切换主属性加15点，附带攻速或技能增强很百搭",
        "item_yasha" => "加敏捷攻速和移速，物理核心三刀之一",
        "item_aether_lens" => "大幅加施法距离和魔法恢复，远程安全丢技能",
        "item_glimmer_cape" => "给队友或自己隐身加魔抗护盾，救人躲技能",
        "item_demon_edge" => "直接加高额攻击力的物理顶级散件",
        "item_force_staff" => "把目标往前推600码，躲首领地板技或救队友",
        "item_vladmir" => "全队20%吸血+18%攻击+护甲光环，队里必出一件",
        "item_blink" => "1200码瞬间位移，躲首领终极技能或先手开团",
        "item_rod_of_atos" => "远程缠绕定身怪物2秒，稳控高危怪",
        "item_armlet" => "开启暴涨力量攻击和护甲，近战拼命输出装",
        "item_specialists_array" => "远程普通攻击30%分裂打多目标，物理清群怪利器",
        "item_solar_crest" => "给核心套350物理盾加60攻速护甲，顶级辅助装",
        "item_consecrated_wraps" => "定期叠层加移速和耐久，承伤施法拉扯好用",
        "item_cyclone" => "吹风无敌2.5秒躲致命技能，还能驱散负面",
        "item_phylactery" => "单体技能附带额外伤害和减速，技能流前期利器",
        "item_echo_sabre" => "普通攻击双连击减速，搭充能+1每刀连击勿急升鱼叉",
        "item_dc_enchanted_quiver" => "定期强化普通攻击必中加275魔伤并加远程射程",
        "item_meteor_hammer" => "引导砸陨星造成大范围眩晕和持续灼烧",
        "item_witch_blade" => "普通攻击附带按智力结算的毒伤和减速，智力输出装",
        "item_eagle" => "加25点高额敏捷的顶级属性散件",
        "item_mystic_staff" => "加25点高额智力的顶级属性散件",
        "item_reaver" => "加25点高额力量的顶级属性散件",
        "item_ultimate_orb" => "全属性+15的顶级全能合成散件",
        "item_maelstrom" => "普通攻击25%触发弹射闪电，物理前期清群怪首选",
        "item_dagon" => "一键高额单体魔法爆发并带技能吸血，1级可升级",
        "item_soul_booster" => "大幅同时加生命值与魔法值，合成玲珑心血精石",
        "item_mage_slayer" => "普通攻击大幅削弱怪的技能伤害，扛魔法首领神装",
        "item_orchid" => "沉默敌人5秒并在结束时结算30%额外爆发伤害",
        "item_relic" => "直接加超高攻击力的顶级散件，合成辉耀和圣剑类",
        "item_desolator" => "普通攻击减怪6点护甲还能叠攻击，物理破防增伤",
        "item_crimson_guard" => "开盾让全队7秒内格挡大量物理伤害，抗群怪神装",
        "item_pipe" => "给全队套425魔法护盾加魔抗光环，扛魔法首领神装",
        "item_ristuls_devotion" => "统御头盔升级版，全队物理+技能双吸血加攻击光环",
        "item_bfury" => "近战普通攻击带大范围分裂溅射，清怪速度起飞",
        "item_kaya_and_sange" => "加技能增强血量和状态抗性，魔法既能打又站得住",
        "item_moon_shard" => "巨额攻速还能直接吃掉腾格子，后期物理拉满",
        "item_sange_and_yasha" => "加移速攻速血量和抗性，物理拉扯手感最顺",
        "item_yasha_and_kaya" => "加技能增强施法速度和移速，技能连招丝滑流畅",
        "item_black_king_bar" => "开启弱驱散+减益免疫+60%魔抗，硬吃技能不暴毙",
        "item_dagon_2" => "2级达贡之神力，更高单体魔法爆发并带技能吸血",
        "item_ultimate_scepter" => "全面升级英雄终极技能或关键技能，多数英雄质变装",
        "item_dc_boots_of_bearing" => "全队加50攻速15%移速且免减速，高级团队冲锋鞋",
        "item_guardian_greaves" => "卫士胫甲主动全队回血恢复魔法还能自我驱散，辅助核心",
        "item_shivas_guard" => "范围冰环减速增伤并削怪回血，承伤魔法全能甲",
        "item_hurricane_pike" => "飓风长戟拉开距离且远程连射5下无视距离，保命输出一体",
        "item_manta" => "分身躲技能+自我驱散，还能多两个幻象一起打",
        "item_gungir" => "大范围群体缠绕定怪，控场清群怪两不误",
        "item_bloodstone" => "开启技能吸血飙到70%外加减魔抗光环，耐久施法神装",
        "item_harpoon" => "回音刃升级版，把怪拉过来直接两连击减速",
        "item_radiance" => "周围每秒持续灼烧清群怪并带闪避，承伤持续输出",
        "item_crellas_crozier" => "主动虚无免疫物理4秒并加技能增强，魔法保命增伤杖",
        "item_butterfly" => "超高敏捷攻速加闪避，敏捷物理后期攻防一体",
        "item_monkey_king_bar" => "80%无视闪避并附带额外魔伤，专治高闪避怪",
        "item_refresher" => "一键重置全部技能和物品冷却，双终极技能瞬间清场",
        "item_satanic" => "开启弱驱散+175%超高吸血，残血两下吸满站撸",
        "item_octarine_core" => "全面缩短技能与物品冷却并加大量生命与魔法值，施法核心",
        "item_assault" => "全队加攻速护甲并减怪护甲，团队物理顶级光环",
        "item_greater_crit" => "普通攻击30%几率225%超高暴击，物理后期最高输出",
        "item_dagon_3" => "3级达贡之神力，高额单体魔法爆发并带技能吸血",
        "item_ethereal_blade" => "把目标变虚无并大幅放大其受到的魔法伤害",
        "item_caduceus" => "原力法杖升级版，推人600码同时触发额外技能伤害",
        "item_mjollnir" => "雷神之锤高攻速连锁闪电，套电盾挨打也能电全场",
        "item_skadi" => "普通攻击大幅减速并削弱首领回血，全属性耐久输出装",
        "item_hydras_breath" => "普通攻击多重箭齐射还带百分比剧毒，远程物理清场神装",
        "item_berserkers_sabatons" => "臂章鞋开启加攻加力加甲还能穿人，近战物理极品鞋",
        "item_devastator" => "圣斧普通攻击挂智力毒伤并大幅减怪魔抗，智力攻击神装",
        "item_starforge" => "高级陨星锤，更大范围砸晕清群怪并补全属性",
        "item_bloodthorn" => "沉默敌人5秒且期间攻击必中，结束后炸60%总伤",
        "item_dagon_4" => "4级达贡之神力，超高单体魔法爆发并带技能吸血",
        "item_arcane_blink" => "1400码超远闪现，落地立刻恢复生命与魔法，施法顶级位移",
        "item_overwhelming_blink" => "跳进怪堆炸范围伤害并减速，承伤开团神位移",
        "item_swift_blink" => "跳完暴涨移速攻速和相位穿人，尾王躲技能输出兼备",
        "item_wind_waker" => "吹起自己能移动躲致命伤，也能救队友，保命天花板",
        "item_dagon_5" => "满级5级达贡之神力，极致单体魔法瞬间蒸发并大口吸血",

        // All 28 Active Antiques (zero blank, zero cryptic tags!)
        "item_necronomicon" => "召唤死灵战士与射手协同输出，1级古董召唤书",
        "item_dc_minotaur_horn" => "带3秒减益免疫高速冲锋撞晕一路怪，承伤切入保命神装",
        "item_necronomicon_2" => "2级死灵书，召唤更强双死灵协同清怪并反隐",
        "item_dc_khanda" => "单体技能附带60%攻击力暴击魔伤，物理技能流核爆装",
        "item_dc_timeless_relic" => "大幅提高技能伤害并延长所有负面控制时间，施法神古董",
        "item_dc_princes_knife" => "周期普通攻击直接把怪变羊1.5秒，自带强控的物理古董",
        "item_dc_force_boots" => "推自己750码还能驱散，且被动+200施法距离的顶级鞋",
        "item_dc_paladin_sword" => "高额攻击力加吸血与治疗增强，物理站撸续航神古董",
        "item_necronomicon_3" => "3级死灵书，召唤高伤死灵小队帮你分摊伤害和清场",
        "item_dc_havoc_hammer" => "把周围怪拉一起重击减速并按力量炸魔伤，力量英雄神装",
        "item_dc_spell_prism" => "全技能和物品大幅减冷却加全属性，施法通用神器",
        "item_treads_of_ermacor" => "超级动力鞋，可切+30主属性并附带+12其他全属性",
        "item_dc_elven_tunic" => "高额攻速移速与闪避三合一，物理拉扯手感拉满",
        "item_wand_of_the_brine" => "给队友套3秒无敌回血泡泡，极限保人救命的顶级古董",
        "item_dc_telescope" => "全队光环同时加远程射程和施法距离，团队远程神器",
        "item_dc_giants_ring" => "变巨无视碰撞穿怪走，每秒按100%力量踩伤脚下敌人",
        "item_slippers_of_the_abyss" => "开主动穿人暴涨110攻速和30%移速，物理顶级输出鞋",
        "item_dc_trickster_cloak" => "给队友和自己加护甲攻速移速并带魔抗闪避，攻守兼备",
        "item_watchers_gaze" => "石化前方锥形敌人4秒并让其多吃25%物理伤害，强控增伤",
        "item_dc_vindicators_axe" => "开启加100攻速移速且被控时获高额护甲，狂战输出斧",
        "item_necronomicon_4" => "冥灵书一口气召唤4个大恶魔持续65秒，召唤流毕业神器",
        "item_dc_ballista" => "远程+350射程，普通攻击必中加250魔伤还带击退",
        "item_dc_penta_edged_sword" => "周期普通攻击必暴185%，还大幅减怪移速和攻速",
        "item_dc_trident" => "散华夜叉慧光三刀合一，攻速移速技能增强抗性全属性拉满",
        "item_dc_apex" => "按百分比巨幅放大主属性，后期属性暴涨的毕业神器",
        "item_dc_arcanists_armor" => "开盾给全队套425纯伤护盾加25%反伤，全队减伤神甲",
        "item_dc_devils_will" => "900魔伤爆发加技能增幅被动，魔法单点秒杀毕业古董",
        "item_dc_vermillion_robe" => "给全队套7秒全物理格挡并附带范围灼烧，高难最贵神袍",
        _ => return None,
    };
    Some(s)
}

/// Curated, win_model-verified valid archetypes for all 31 Midway of Madness heroes.
fn hero_archetypes(short: &str) -> Vec<Archetype> {
    use Archetype::*;
    match short {
        "arc_warden" => vec![Physical, Magic],
        "axe" => vec![Frontline, Magic],
        "bex" => vec![Magic, Support],
        "crystal_maiden" => vec![Magic, Support],
        "dark_seer" => vec![Frontline, Magic, Support],
        "dawnbreaker" => vec![Frontline, Physical, Support],
        "dazzle" => vec![Support, Magic],
        "gyrocopter" => vec![Physical, Magic],
        "hoodwink" => vec![Physical, Magic],
        "invoker" => vec![Magic, Physical],
        "keeper_of_the_light" => vec![Support, Magic],
        "kez" => vec![Physical, Frontline],
        "kunkka" => vec![Frontline, Physical, Magic],
        "largo" => vec![Support, Magic, Frontline],
        "legion_commander" => vec![Frontline, Physical],
        "lina" => vec![Magic, Physical],
        "marci" => vec![Physical, Frontline],
        "mars" => vec![Frontline, Physical],
        "mirana" => vec![Physical, Magic],
        "muerta" => vec![Physical, Magic],
        "oracle" => vec![Support, Magic],
        "shredder" => vec![Frontline, Magic],
        "snapfire" => vec![Magic, Physical, Support],
        "sniper" => vec![Physical, Magic],
        "spirit_breaker" => vec![Frontline, Magic],
        "techies" => vec![Magic, Support],
        "troll_warlord" => vec![Physical, Magic],
        "ursa" => vec![Physical, Frontline],
        "venomancer" => vec![Magic, Physical, Support],
        "void_spirit" => vec![Magic, Physical],
        "windrunner" => vec![Physical, Magic],
        _ => vec![Physical, Magic],
    }
}

fn hero_zh_name(short: &str, fallback_en: &str) -> String {
    match short {
        "arc_warden" => "天穹守望者",
        "axe" => "斧王",
        "bex" => "贝克斯",
        "crystal_maiden" => "水晶室女",
        "dark_seer" => "黑暗贤者",
        "dawnbreaker" => "破晓辰星",
        "dazzle" => "戴泽",
        "gyrocopter" => "矮人直升机",
        "hoodwink" => "森海飞霞",
        "invoker" => "祈求者",
        "keeper_of_the_light" => "光之守卫",
        "kez" => "凯",
        "kunkka" => "昆卡",
        "largo" => "拉戈",
        "legion_commander" => "军团指挥官",
        "lina" => "莉娜",
        "marci" => "玛西",
        "mars" => "玛尔斯",
        "mirana" => "米拉娜",
        "muerta" => "琼英碧灵",
        "oracle" => "神谕者",
        "shredder" => "伐木机",
        "snapfire" => "电炎绝手",
        "sniper" => "狙击手",
        "spirit_breaker" => "裂魂人",
        "techies" => "工程师",
        "troll_warlord" => "巨魔战将",
        "ursa" => "熊战士",
        "venomancer" => "剧毒术士",
        "void_spirit" => "虚无之灵",
        "windrunner" => "风行者",
        _ => fallback_en,
    }
    .to_string()
}

/// Per-archetype Core vs Utility taxonomy (spec §5.3).
/// Returns `(core_archetypes, utility_archetypes, combined_archetypes)`.
fn classify_item_taxonomy(
    id: &str,
    values: Option<&Value>,
    desc_en: &str,
) -> (Vec<Archetype>, Vec<Archetype>, Vec<Archetype>) {
    use Archetype::*;

    let explicit: Option<(Vec<Archetype>, Vec<Archetype>)> = match id {
        // ---- Mandatory locked placements from spec §5.3 ----
        "item_watchers_gaze" => Some((vec![Physical, Frontline], vec![])),
        "item_desolator" => Some((vec![Physical], vec![Frontline])),
        "item_dc_telescope" => Some((vec![Magic, Support], vec![])),
        "item_dc_trickster_cloak" => Some((vec![Frontline, Support], vec![])),
        "item_vladmir"
        | "item_ristuls_devotion"
        | "item_solar_crest"
        | "item_crimson_guard"
        | "item_pipe"
        | "item_guardian_greaves"
        | "item_dc_boots_of_bearing"
        | "item_mekansm"
        | "item_ancient_janggo"
        | "item_pavise"
        | "item_dc_arcanists_armor" => Some((vec![Frontline, Support], vec![])),
        "item_glimmer_cape" => Some((vec![Support], vec![Frontline, Magic])),
        "item_wand_of_the_brine" => Some((vec![Support, Frontline], vec![Magic])),
        "item_manta" => Some((vec![Physical], vec![Frontline])),
        "item_orchid" => Some((vec![Physical, Magic], vec![])),
        "item_gungir" => Some((vec![Physical, Magic], vec![Support])),
        "item_dc_princes_knife" => Some((vec![Physical], vec![Magic, Support])),
        "item_crellas_crozier" => Some((vec![Magic, Support], vec![])),
        "item_refresher" => Some((vec![Magic, Frontline, Support], vec![Physical])),
        "item_ultimate_scepter" | "item_aghanims_shard" => {
            Some((vec![Physical, Magic, Frontline, Support], vec![]))
        }
        "item_satanic" => Some((vec![], vec![Physical, Frontline])),
        "item_vampire_fangs" => Some((vec![], vec![Physical, Magic])),
        "item_black_king_bar"
        | "item_wind_waker"
        | "item_dc_force_boots"
        | "item_blink" => Some((vec![], vec![Physical, Magic, Frontline, Support])),
        "item_swift_blink" => Some((vec![], vec![Physical])),
        "item_arcane_blink" => Some((vec![], vec![Magic, Support, Frontline])),
        "item_overwhelming_blink" => Some((vec![], vec![Frontline])),
        "item_force_staff" | "item_cyclone" => Some((vec![], vec![Magic, Support, Frontline])),
        "item_hurricane_pike" => Some((vec![], vec![Physical, Magic, Support])),
        "item_ghost" => Some((vec![], vec![Magic, Support])),
        "item_rod_of_atos" => Some((vec![], vec![Magic, Support, Physical])),
        "item_mage_slayer" => Some((vec![], vec![Physical, Frontline])),
        "item_dc_minotaur_horn" => Some((vec![Frontline], vec![Physical])),
        "item_caduceus" => Some((vec![Magic], vec![Support])),

        // ---- Finished Physical Core ----
        "item_greater_crit"
        | "item_lesser_crit"
        | "item_dc_ballista"
        | "item_dc_penta_edged_sword"
        | "item_butterfly"
        | "item_monkey_king_bar"
        | "item_hydras_breath"
        | "item_mjollnir"
        | "item_maelstrom"
        | "item_bfury"
        | "item_echo_sabre"
        | "item_harpoon"
        | "item_specialists_array"
        | "item_dc_enchanted_quiver"
        | "item_dc_elven_tunic"
        | "item_dc_vindicators_axe"
        | "item_slippers_of_the_abyss"
        | "item_berserkers_sabatons"
        | "item_dragon_lance"
        | "item_sange_and_yasha"
        | "item_skadi"
        | "item_bloodthorn"
        | "item_dc_paladin_sword"
        | "item_armlet"
        | "item_mask_of_madness"
        | "item_moon_shard"
        | "item_falcon_blade"
        | "item_power_treads"
        | "item_phase_boots" => Some((vec![Physical], vec![])),

        // ---- Finished Magic Core ----
        "item_dc_spell_prism"
        | "item_octarine_core"
        | "item_dc_timeless_relic"
        | "item_dc_devils_will"
        | "item_dc_vermillion_robe"
        | "item_ethereal_blade"
        | "item_dagon"
        | "item_dagon_2"
        | "item_dagon_3"
        | "item_dagon_4"
        | "item_dagon_5"
        | "item_bloodstone"
        | "item_kaya"
        | "item_kaya_and_sange"
        | "item_yasha_and_kaya"
        | "item_veil_of_discord"
        | "item_aether_lens"
        | "item_phylactery"
        | "item_dc_khanda"
        | "item_devastator"
        | "item_witch_blade"
        | "item_starforge"
        | "item_meteor_hammer"
        | "item_dc_quickening_charm" => Some((vec![Magic], vec![])),

        // ---- Finished Frontline Core ----
        "item_dc_giants_ring"
        | "item_dc_havoc_hammer"
        | "item_shivas_guard"
        | "item_radiance"
        | "item_assault"
        | "item_vanguard"
        | "item_consecrated_wraps" => Some((vec![Frontline], vec![])),

        // ---- Finished Support / Boots ----
        "item_arcane_boots" | "item_dc_tranquil_boots" => Some((vec![Support, Magic], vec![])),

        // ---- Multi-archetype Hybrid Core ----
        "item_dc_trident" | "item_dc_apex" | "item_treads_of_ermacor" | "item_dc_vambrace" => {
            Some((vec![Physical, Magic, Frontline], vec![]))
        }
        "item_necronomicon"
        | "item_necronomicon_2"
        | "item_necronomicon_3"
        | "item_necronomicon_4" => Some((vec![Magic, Frontline, Support], vec![])),
        _ => None,
    };

    let (core, util) = if let Some(pair) = explicit {
        pair
    } else {
        let mut archs = Vec::new();
        let keys_str = values
            .and_then(|v| v.as_object())
            .map(|o| o.keys().cloned().collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let text = format!("{keys_str} {}", desc_en.to_ascii_lowercase());

        if text.contains("damage")
            || text.contains("attack_speed")
            || text.contains("crit")
            || text.contains("agility")
        {
            archs.push(Physical);
        }
        if text.contains("spell")
            || text.contains("intellect")
            || text.contains("mana")
            || text.contains("cooldown")
        {
            archs.push(Magic);
        }
        if text.contains("armor")
            || text.contains("health")
            || text.contains("strength")
            || text.contains("block")
            || text.contains("magic_resist")
        {
            archs.push(Frontline);
        }
        if text.contains("aura")
            || text.contains("heal")
            || text.contains("ally")
            || text.contains("barrier")
        {
            archs.push(Support);
        }
        if archs.is_empty() {
            archs.push(Frontline);
        }
        (archs, vec![])
    };

    let mut combined = core.clone();
    for a in &util {
        if !combined.contains(a) {
            combined.push(*a);
        }
    }
    (core, util, combined)
}

fn classify_souvenir_archetypes(desc_en: &str, name_en: &str) -> Vec<Archetype> {
    use Archetype::*;
    let t = format!("{} {}", name_en.to_ascii_lowercase(), desc_en.to_ascii_lowercase());
    let mut out = Vec::new();
    if t.contains("attack") || t.contains("crit") || t.contains("physical") || t.contains("agility") {
        out.push(Physical);
    }
    if t.contains("spell") || t.contains("magical") || t.contains("magic") || t.contains("cooldown") || t.contains("cast") || t.contains("mana") {
        out.push(Magic);
    }
    if t.contains("armor") || t.contains("health") || t.contains("strength") || t.contains("damage taken") || t.contains("block") {
        out.push(Frontline);
    }
    if t.contains("ally") || t.contains("allies") || t.contains("heal") || t.contains("barrier") || t.contains("aura") {
        out.push(Support);
    }
    out
}

fn parse_recipes(v: &Value) -> (i32, Vec<Vec<String>>) {
    let Some(r) = v.get("recipe") else {
        return (0, Vec::new());
    };
    if r.is_null() {
        return (0, Vec::new());
    }
    let recipe_cost = r
        .get("recipe_cost")
        .or_else(|| r.get("scroll_cost"))
        .and_then(|x| x.as_i64())
        .unwrap_or(0) as i32;

    let mut variants = Vec::new();
    if let Some(arr) = r.get("variants").and_then(|x| x.as_array()) {
        for var in arr {
            if let Some(parts) = var.as_array() {
                let ps: Vec<String> = parts
                    .iter()
                    .filter_map(|p| p.as_str().map(String::from))
                    .collect();
                if !ps.is_empty() {
                    variants.push(ps);
                }
            }
        }
    }
    if variants.is_empty() {
        if let Some(parts) = r.get("components").and_then(|x| x.as_array()) {
            let ps: Vec<String> = parts
                .iter()
                .filter_map(|p| p.as_str().map(String::from))
                .collect();
            if !ps.is_empty() {
                variants.push(ps);
            }
        }
    }
    (recipe_cost, variants)
}

fn fetch_or_cache_icon(
    agent: &ureq::Agent,
    cache_dir: &Path,
    id: &str,
    rel_path: Option<&str>,
) -> Option<Vec<u8>> {
    let cache_file = cache_dir.join(format!("{id}.jpg"));
    if let Ok(bytes) = fs::read(&cache_file) {
        if bytes.len() > 200 {
            return Some(bytes);
        }
    }

    let mut urls = Vec::new();
    if let Some(rel) = rel_path.filter(|s| !s.is_empty()) {
        urls.push(format!("{WIKI_ICON_BASE}{rel}"));
    }
    let short = id.trim_start_matches("item_");
    let short_no_dc = short.trim_start_matches("dc_");
    urls.push(format!("{STEAM_ITEM_CDN}{short}.png"));
    if short_no_dc != short {
        urls.push(format!("{STEAM_ITEM_CDN}{short_no_dc}.png"));
    }
    urls.push(format!(
        "https://cdn.akamai.steamstatic.com/apps/dota2/images/dota_react/items/{short}.png"
    ));
    if short_no_dc != short {
        urls.push(format!(
            "https://cdn.akamai.steamstatic.com/apps/dota2/images/dota_react/items/{short_no_dc}.png"
        ));
    }

    for url in urls {
        for attempt in 0..2 {
            match agent.get(&url).set("User-Agent", "DBT-AssetPipeline/0.5").call() {
                Ok(resp) => {
                    let mut raw = Vec::new();
                    if resp.into_reader().take(5 * 1024 * 1024).read_to_end(&mut raw).is_ok()
                        && raw.len() > 100
                    {
                        if let Ok(img) = image::load_from_memory(&raw) {
                            // Composite RGBA onto Forged-Iron obsidian backdrop before JPEG encoding
                            let rgba = img.resize_exact(88, 64, FilterType::Lanczos3).to_rgba8();
                            let mut rgb = image::RgbImage::new(88, 64);
                            for (x, y, px) in rgba.enumerate_pixels() {
                                let a = px[3] as f32 / 255.0;
                                let r = (px[0] as f32 * a + 11.0 * (1.0 - a)).round() as u8;
                                let g = (px[1] as f32 * a + 13.0 * (1.0 - a)).round() as u8;
                                let b = (px[2] as f32 * a + 16.0 * (1.0 - a)).round() as u8;
                                rgb.put_pixel(x, y, image::Rgb([r, g, b]));
                            }
                            let mut out = Cursor::new(Vec::new());
                            let mut enc = JpegEncoder::new_with_quality(&mut out, 88);
                            if enc.encode_image(&DynamicImage::ImageRgb8(rgb)).is_ok() {
                                let jpg = out.into_inner();
                                let _ = fs::write(&cache_file, &jpg);
                                return Some(jpg);
                            }
                        }
                    }
                }
                Err(_) if attempt == 0 => {
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(_) => {}
            }
        }
    }
    None
}

fn fallback_placeholder_jpg(icon_id: u16, category: ItemCategory) -> Vec<u8> {
    let mut img = RgbaImage::new(88, 64);
    let (r0, g0, b0): (u8, u8, u8) = match category {
        ItemCategory::Antique => (142, 102, 52),
        ItemCategory::Special => (96, 68, 128),
        ItemCategory::Normal => (58, 72, 88),
    };
    let hash = (icon_id.wrapping_mul(73) % 40) as u8;
    for y in 0..64 {
        for x in 0..88 {
            let border = !(3..85).contains(&x) || !(3..61).contains(&y);
            let px = if border {
                Rgba([184, 151, 88, 255])
            } else {
                Rgba([
                    r0.saturating_add((x as u8 / 3).wrapping_add(hash) % 28),
                    g0.saturating_add((y as u8 / 2) % 24),
                    b0.saturating_add(((x + y) as u8 / 4) % 24),
                    255,
                ])
            };
            img.put_pixel(x, y, px);
        }
    }
    let mut out = Cursor::new(Vec::new());
    let mut enc = JpegEncoder::new_with_quality(&mut out, 85);
    let _ = enc.encode_image(&DynamicImage::ImageRgba8(img).to_rgb8());
    out.into_inner()
}

pub fn cmd_build_midway(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut src_root = std::env::var("DBT_MOM_SRC")
        .or_else(|_| std::env::var("FULCRUM_MOM_SRC"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root.join("xtask/data/mom-upstream"));
    let mut skip_download = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--src" => {
                if let Some(p) = args.get(i + 1) {
                    src_root = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--offline" => {
                skip_download = true;
            }
            _ => {}
        }
        i += 1;
    }

    let read_json = |rel: &str| -> Result<Value, String> {
        let p = src_root.join(rel);
        let text = fs::read_to_string(&p)
            .map_err(|e| format!("Failed to read {}: {e}", p.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("Invalid JSON {}: {e}", p.display()))
    };

    let items_v = read_json("data/items.json")?;
    let affixes_v = read_json("data/affixes.json")?;
    let souvs_v = read_json("data/souvenirs.json")?;
    let icons_v = read_json("data/icons_manifest.json")?;
    let wm_v = read_json("src/core/data/win_model.json")?;
    let tables_v = read_json("src/core/data/tables.json")?;
    let eco_v = read_json("src/core/data/economy.json")?;

    // 1. Parse items (199) + verify 100% blurb_zh coverage
    let raw_items = items_v
        .as_array()
        .ok_or("data/items.json must be an array")?;
    let icon_map = icons_v
        .get("items")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let mut items = Vec::with_capacity(raw_items.len());
    let mut boots_ids: HashMap<String, Vec<Vec<String>>> = HashMap::new();
    for raw in raw_items {
        let id = raw["id"].as_str().unwrap_or("").to_string();
        let (_, recipes) = parse_recipes(raw);
        boots_ids.insert(id, recipes);
    }

    fn has_boots(id: &str, map: &HashMap<String, Vec<Vec<String>>>, depth: usize) -> bool {
        if id == "item_boots" {
            return true;
        }
        if depth > 6 {
            return false;
        }
        map.get(id)
            .is_some_and(|rs| rs.iter().flatten().any(|p| has_boots(p, map, depth + 1)))
    }

    let cache_dir = repo_root.join("target").join("midway_icon_cache");
    let _ = fs::create_dir_all(&cache_dir);

    // Fetch all real icons concurrently across 8 worker threads so baking completes in a few seconds.
    let icon_jobs: Vec<(usize, String, ItemCategory, Option<String>)> = raw_items
        .iter()
        .enumerate()
        .map(|(idx, raw)| {
            let id = raw["id"].as_str().unwrap_or("").to_string();
            let category = match raw["category"].as_str().unwrap_or("normal") {
                "antique" => ItemCategory::Antique,
                "special" => ItemCategory::Special,
                _ => ItemCategory::Normal,
            };
            let rel = icon_map
                .get(&id)
                .and_then(|v| v.as_str())
                .map(String::from);
            (idx, id, category, rel)
        })
        .collect();

    let fetched_icons: std::sync::Mutex<Vec<Option<Vec<u8>>>> =
        std::sync::Mutex::new(vec![None; raw_items.len()]);
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let workers = if skip_download { 1 } else { 8 };
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let agent = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(6))
                    .timeout_read(Duration::from_secs(12))
                    .build();
                loop {
                    let i = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= icon_jobs.len() {
                        break;
                    }
                    let (idx, ref id, _, ref rel) = icon_jobs[i];
                    let res = if skip_download {
                        let cf = cache_dir.join(format!("{id}.jpg"));
                        fs::read(&cf).ok().filter(|b| b.len() > 200)
                    } else {
                        fetch_or_cache_icon(&agent, &cache_dir, id, rel.as_deref())
                    };
                    if let Some(bytes) = res {
                        fetched_icons.lock().unwrap()[idx] = Some(bytes);
                    }
                }
            });
        }
    });
    let mut fetched_icons = fetched_icons.into_inner().unwrap();

    let mut atlas_entries: Vec<(u16, Vec<u8>)> = Vec::with_capacity(raw_items.len());
    let mut fetched_real = 0usize;
    let mut missing_shop_icons: Vec<String> = Vec::new();
    let mut missing_special_icons: Vec<String> = Vec::new();

    for (idx, raw) in raw_items.iter().enumerate() {
        let icon_id = (idx + 1) as u16;
        let id = raw["id"].as_str().unwrap_or("").to_string();
        let category = match raw["category"].as_str().unwrap_or("normal") {
            "antique" => ItemCategory::Antique,
            "special" => ItemCategory::Special,
            _ => ItemCategory::Normal,
        };
        let en = raw["name_en"].as_str().unwrap_or(&id).to_string();
        let zh = raw["name_zh"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&en)
            .to_string();
        let blurb_zh = plain_blurb_zh(&id)
            .ok_or_else(|| format!("Missing curated plain_blurb_zh for item `{id}` ({zh})!"))?
            .to_string();
        let char_count = blurb_zh.chars().count();
        if !(8..=28).contains(&char_count)
            || blurb_zh.contains('—')
            || blurb_zh.contains('；')
            || blurb_zh.contains(';')
        {
            return Err(format!(
                "Invalid plain_blurb_zh for {id} ({char_count} chars): {blurb_zh}"
            ));
        }

        let cost = raw["cost"].as_i64().unwrap_or(0) as i32;
        let (recipe_cost, recipes) = parse_recipes(raw);
        let heroes: Vec<String> = raw["heroes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|h| h.as_str().map(String::from))
            .collect();
        let sockets = raw["sockets"].as_i64().unwrap_or(0) as i32;
        let cooldown = raw["cooldown"]
            .as_f64()
            .or_else(|| {
                raw["cooldown"].as_str().and_then(|s| {
                    s.split_whitespace()
                        .filter_map(|t| t.parse::<f64>().ok())
                        .rfind(|v| *v > 0.0)
                })
            })
            .unwrap_or(0.0) as f32;
        let desc_en = raw["description_en"].as_str().unwrap_or("");
        let meta = extract_item_official_meta(&id, raw);
        let active = meta.active;
        let is_toggle = meta.is_toggle;
        let (core_archetypes, utility_archetypes, archetypes) =
            classify_item_taxonomy(&id, raw.get("values"), desc_en);
        let is_boots = has_boots(&id, &boots_ids, 0);

        let jpg = if let Some(real) = fetched_icons[idx].take() {
            fetched_real += 1;
            real
        } else {
            if category == ItemCategory::Special {
                missing_special_icons.push(id.clone());
            } else {
                missing_shop_icons.push(id.clone());
            }
            fallback_placeholder_jpg(icon_id, category)
        };
        atlas_entries.push((icon_id, jpg));

        items.push(MidwayItem {
            id,
            icon_id,
            category,
            zh,
            en,
            blurb_zh,
            cost,
            recipe_cost,
            recipes,
            heroes,
            sockets,
            active,
            cooldown,
            is_toggle,
            behavior: meta.behavior,
            mana_cost: meta.mana_cost,
            has_passive_cd: meta.has_passive_cd,
            is_aoe_scalable: meta.is_aoe_scalable,
            stats: meta.stats,
            stat_passive_gold_value: meta.stat_passive_gold_value,
            archetypes,
            core_archetypes,
            utility_archetypes,
            is_boots,
        });
    }

    // 2. Parse global win_model items & team pairs
    let mut global_items = BTreeMap::new();
    if let Some(gi) = wm_v.pointer("/g/item").and_then(|v| v.as_object()) {
        for (k, v) in gi {
            if let (Some(d), Some(n)) = (v[0].as_f64(), v[1].as_f64()) {
                global_items.insert(k.clone(), (d as f32, n as f32));
            }
        }
    }

    let mut team_pairs = BTreeMap::new();
    if let Some(tp) = wm_v.pointer("/team/p").and_then(|v| v.as_object()) {
        for (k, v) in tp {
            if let (Some(d), Some(n)) = (v[0].as_f64(), v[1].as_f64()) {
                team_pairs.insert(k.clone(), (d as f32, n as f32));
            }
        }
    }

    // 3. Parse 31 heroes
    let names_obj = tables_v["NAMES"]
        .as_object()
        .ok_or("tables.json NAMES missing")?;
    let mut heroes = Vec::with_capacity(names_obj.len());
    for (short, en_v) in names_obj {
        let npc = format!("npc_dota_hero_{short}");
        let en = en_v.as_str().unwrap_or(short).to_string();
        let zh = hero_zh_name(short, &en);
        let role = tables_v["ROLE"][short]
            .as_str()
            .unwrap_or("rphys")
            .to_string();
        let eco = eco_v["hero"][&npc].as_f64().unwrap_or(1.0) as f32;

        let parse_pair_map = |ptr: &str| -> BTreeMap<String, (f32, f32)> {
            let mut m = BTreeMap::new();
            if let Some(obj) = wm_v.pointer(ptr).and_then(|v| v.as_object()) {
                for (k, v) in obj {
                    if let (Some(d), Some(n)) = (v[0].as_f64(), v[1].as_f64()) {
                        m.insert(k.clone(), (d as f32, n as f32));
                    }
                }
            }
            m
        };

        let item_stats = parse_pair_map(&format!("/h/{npc}/item"));
        let late_stats = parse_pair_map(&format!("/late/{npc}"));
        let souv_stats = parse_pair_map(&format!("/h/{npc}/souv"));
        let aug_stats = parse_pair_map(&format!("/h/{npc}/aug"));

        heroes.push(MidwayHero {
            npc,
            short: short.clone(),
            zh,
            en,
            role,
            archetypes: hero_archetypes(short),
            build_archetypes: Vec::new(),
            aghanim_archetype: None,
            eco,
            clear_count: 0,
            clear_share: 0.0,
            mh_win_delta: 0.0,
            total_runs: 0,
            item_stats,
            late_stats,
            souv_stats,
            aug_stats,
        });
    }
    heroes.sort_by(|a, b| a.short.cmp(&b.short));

    // 4. Parse 830 affixes (compose clean Chinese/English names from target_name + stat_label when name_zh is null)
    let mut affixes = Vec::new();
    let g_aug = wm_v.pointer("/g/aug").and_then(|v| v.as_object());
    if let Some(arr) = affixes_v.as_array() {
        for raw in arr {
            let id = raw["id"].as_str().unwrap_or("").to_string();
            let short = id
                .trim_start_matches("item_dark_carnival_affix_")
                .trim_start_matches("affix_")
                .to_string();

            let first_stat_zh = raw["stats"]
                .as_array()
                .and_then(|s| s.first())
                .and_then(|st| st.get("stat_label_zh"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().trim_end_matches([':', '：']).trim())
                .filter(|s| !s.is_empty())
                .map(|s| match s {
                    "DURATION" | "Duration" | "duration" => "持续时间",
                    "COOLDOWN" | "Cooldown" | "cooldown" => "冷却时间",
                    "DAMAGE" | "Damage" | "damage" => "伤害",
                    "RADIUS" | "Radius" | "radius" => "作用范围",
                    _ => s,
                });
            let first_stat_en = raw["stats"]
                .as_array()
                .and_then(|s| s.first())
                .and_then(|st| st.get("stat_label_en"))
                .and_then(|v| v.as_str())
                .map(|s| s.trim().trim_end_matches([':', '：']).trim())
                .filter(|s| !s.is_empty());

            let target_en = raw["target_name_en"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let target_zh = raw["target_name_zh"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let pool = raw["pool"].as_str().unwrap_or("").to_string();
            let en = match id.as_str() {
                "item_dark_carnival_affix_item_stat_bonus" => "Stat and Passive Bonuses".to_string(),
                "item_dark_carnival_affix_item_active_bonus" => "Active Ability Bonuses".to_string(),
                "item_dark_carnival_affix_item_extra_charge" => "Extra Charges".to_string(),
                "item_dark_carnival_affix_support_adjacent" => "Adjacent Augment Power".to_string(),
                "item_dark_carnival_affix_support_all" => "Augment Power".to_string(),
                _ if raw["name_en"].as_str().map(str::trim).is_some_and(|s| !s.is_empty()) => {
                    raw["name_en"].as_str().unwrap().trim().trim_end_matches(" (%)").to_string()
                }
                _ => match (target_en, first_stat_en) {
                    (Some(t), Some(st)) => format!("{t} - {}", st.trim_end_matches(" (%)")),
                    (Some(t), None) => t.to_string(),
                    (None, Some(st)) => st.trim_end_matches(" (%)").to_string(),
                    (None, None) => short.replace('_', " "),
                },
            };

            // For Item-pool affixes, use official Valve in-game shop `stat_label_zh` (never wiki-synthesized `name_zh`).
            let zh = if pool == "Item" {
                first_stat_zh
                    .map(|s| s.trim_end_matches(" (%)").to_string())
                    .unwrap_or_else(|| en.clone())
            } else if let Some(n) = raw["name_zh"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                n.trim_end_matches(" (%)").to_string()
            } else {
                match (target_zh, first_stat_zh) {
                    (Some(t), Some(st)) => format!("{t}·{}", st.trim_end_matches(" (%)")),
                    (Some(t), None) => t.to_string(),
                    (None, Some(st)) => st.trim_end_matches(" (%)").to_string(),
                    (None, None) => en.clone(),
                }
            };

            if zh.trim().is_empty() || zh.contains('_') {
                return Err(format!(
                    "Affix `{id}` produced raw/empty display name `{zh}` — must never leak internal IDs"
                ));
            }

            let hero = raw["target_hero"].as_str().unwrap_or("").to_string();
            let target = raw["target_id"].as_str().unwrap_or("").to_string();
            let global_delta = g_aug
                .and_then(|m| m.get(&short).or_else(|| m.get(&id)))
                .and_then(|v| v[0].as_f64())
                .unwrap_or(0.0) as f32;

            let mut tier_vals = Vec::new();
            if let Some(stats) = raw["stats"].as_array() {
                for st in stats {
                    if let Some(tv) = st.get("tiers").and_then(|x| x.as_array()) {
                        let mut arr5 = [0.0f32; 5];
                        for (ti, v) in tv.iter().take(5).enumerate() {
                            arr5[ti] = v.as_f64().unwrap_or(0.0) as f32;
                        }
                        tier_vals.push(arr5);
                    } else if let Some(obj) = st.get("tiers").and_then(|x| x.as_object()) {
                        let mut arr5 = [0.0f32; 5];
                        for (ti, k) in ["common", "uncommon", "rare", "legendary", "ancient"]
                            .iter()
                            .enumerate()
                        {
                            if let Some(v) = obj.get(*k).and_then(|x| x.as_f64()) {
                                arr5[ti] = v as f32;
                            }
                        }
                        tier_vals.push(arr5);
                    }
                }
            }

            affixes.push(MidwayAffix {
                id,
                short,
                zh,
                en,
                pool,
                hero,
                target,
                tier_vals,
                global_delta,
            });
        }
    }

    // 5. Parse 186 souvenirs
    let mut souvenirs = Vec::new();
    let g_souv = wm_v.pointer("/g/souv").and_then(|v| v.as_object());
    if let Some(arr) = souvs_v.as_array() {
        for raw in arr {
            let id = raw["id"].as_str().unwrap_or("").to_string();
            let short = id
                .trim_start_matches("item_dark_carnival_relic_")
                .to_string();
            let en = raw["name_en"].as_str().unwrap_or(&short).to_string();
            let zh = raw["name_zh"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&en)
                .to_string();
            let desc_en = raw["description_en"].as_str().unwrap_or("");
            let archetypes = classify_souvenir_archetypes(desc_en, &en);
            let global_delta = g_souv
                .and_then(|m| m.get(&short).or_else(|| m.get(&id)))
                .and_then(|v| v[0].as_f64())
                .unwrap_or(0.0) as f32;
            let core_heroes = raw["heroes_core"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            let flex_heroes = raw["heroes_flex"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            souvenirs.push(MidwaySouvenir {
                id,
                short,
                zh,
                en,
                archetypes,
                global_delta,
                core_heroes,
                flex_heroes,
            });
        }
    }

    // 6. Team auras & overlaps
    let team_auras = vec![
        AuraGroup {
            key: "lifesteal".into(),
            zh: "统御头盔".into(),
            ids: vec!["item_vladmir".into(), "item_ristuls_devotion".into()],
        },
        AuraGroup {
            key: "armor".into(),
            zh: "强袭胸甲".into(),
            ids: vec!["item_assault".into()],
        },
        AuraGroup {
            key: "shiva".into(),
            zh: "希瓦守护".into(),
            ids: vec!["item_shivas_guard".into()],
        },
        AuraGroup {
            key: "heal".into(),
            zh: "大鞋/梅肯".into(),
            ids: vec!["item_mekansm".into(), "item_guardian_greaves".into()],
        },
        AuraGroup {
            key: "pipe".into(),
            zh: "洞察烟斗".into(),
            ids: vec!["item_pipe".into()],
        },
        AuraGroup {
            key: "crimson".into(),
            zh: "赤红甲".into(),
            ids: vec!["item_crimson_guard".into()],
        },
    ];

    let mut overlaps = Vec::new();
    if let Some(arr) = tables_v["OVERLAP"].as_array() {
        for g in arr {
            let key = g["n"].as_str().unwrap_or("").to_string();
            let ids = g["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
            overlaps.push(OverlapGroup { key, ids });
        }
    }

    let neutral_archetypes = Vec::new();

    let midway_data = MidwayData {
        schema_version: 2,
        client_build: "7052".to_string(),
        heroes,
        items,
        affixes,
        souvenirs,
        global_items,
        team_pairs,
        team_auras,
        overlaps,
        neutral_archetypes,
        augment_item_synergy: BTreeMap::new(),
        affix_stack_stats: BTreeMap::new(),
        aug_icon_index: BTreeMap::new(),
    };

    let assets_dir = repo_root.join("assets");
    fs::create_dir_all(&assets_dir).map_err(|e| format!("create assets dir: {e}"))?;

    // Append official generic recipe scroll icon (`ui.recipe`) at fixed RECIPE_SCROLL_ICON_ID.
    if let Some(rel) = icons_v
        .get("ui")
        .and_then(|u| u.get("recipe"))
        .and_then(|v| v.as_str())
    {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout_read(Duration::from_secs(12))
            .build();
        let recipe_jpg = if skip_download {
            let cf = cache_dir.join("ui_recipe.jpg");
            fs::read(&cf).ok().filter(|b| b.len() > 200)
        } else {
            fetch_or_cache_icon(&agent, &cache_dir, "ui_recipe", Some(rel))
        };
        if let Some(jpg) = recipe_jpg {
            atlas_entries.push((RECIPE_SCROLL_ICON_ID, jpg));
        }
    }

    let json_bytes = serde_json::to_vec(&midway_data).map_err(|e| format!("serialize midway_data: {e}"))?;
    let data_path = assets_dir.join("midway_data.json");
    fs::write(&data_path, &json_bytes).map_err(|e| format!("write {}: {e}", data_path.display()))?;

    let atlas_bytes = encode_atlas(&atlas_entries)?;
    let atlas_path = assets_dir.join("midway_items.bin");
    fs::write(&atlas_path, &atlas_bytes).map_err(|e| format!("write {}: {e}", atlas_path.display()))?;

    println!(
        "Baked Midway assets: {} heroes, {} items (100% plain blurb_zh, {}/{} real icons), {} affixes, {} souvenirs\n  -> {} ({:.1} KB)\n  -> {} ({:.1} KB)",
        midway_data.heroes.len(),
        midway_data.items.len(),
        fetched_real,
        midway_data.items.len(),
        midway_data.affixes.len(),
        midway_data.souvenirs.len(),
        data_path.display(),
        json_bytes.len() as f64 / 1024.0,
        atlas_path.display(),
        atlas_bytes.len() as f64 / 1024.0,
    );
    if !missing_shop_icons.is_empty() {
        eprintln!(
            "WARNING: {} shop (normal/antique) items missing real icons: {:?}",
            missing_shop_icons.len(),
            missing_shop_icons
        );
    }
    if !missing_special_icons.is_empty() {
        eprintln!(
            "Note: {} special items fell back to stylized emblem: {:?}",
            missing_special_icons.len(),
            missing_special_icons
        );
    }
    Ok(())
}

fn fetch_or_cache_square_icon(
    agent: &ureq::Agent,
    cache_dir: &Path,
    key: &str,
    rel_path: &str,
) -> Option<Vec<u8>> {
    let safe_name = key.replace(['/', '\\', ':'], "_");
    let cache_file = cache_dir.join(format!("{safe_name}.jpg"));
    if let Ok(bytes) = fs::read(&cache_file) {
        if bytes.len() > 150 {
            return Some(bytes);
        }
    }

    let url = format!("{WIKI_ICON_BASE}{rel_path}");
    for attempt in 0..3 {
        match agent.get(&url).set("User-Agent", "DBT-AssetPipeline/0.6").call() {
            Ok(resp) => {
                let mut raw = Vec::new();
                if resp
                    .into_reader()
                    .take(5 * 1024 * 1024)
                    .read_to_end(&mut raw)
                    .is_ok()
                    && raw.len() > 100
                {
                    let decoded_rgba: Option<image::RgbaImage> = if rel_path.ends_with(".svg") {
                        let opt = resvg::usvg::Options::default();
                        resvg::usvg::Tree::from_data(&raw, &opt).ok().and_then(|tree| {
                            let sz = tree.size();
                            if sz.width() <= 0.0 || sz.height() <= 0.0 {
                                return None;
                            }
                            let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64)?;
                            let sx = 64.0 / sz.width();
                            let sy = 64.0 / sz.height();
                            let scale = sx.min(sy);
                            let tx = (64.0 - sz.width() * scale) * 0.5;
                            let ty = (64.0 - sz.height() * scale) * 0.5;
                            let xf = resvg::tiny_skia::Transform::from_scale(scale, scale)
                                .post_translate(tx, ty);
                            resvg::render(&tree, xf, &mut pixmap.as_mut());
                            let mut rgba = image::RgbaImage::new(64, 64);
                            for (i, chunk) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
                                let a = chunk[3];
                                let (r, g, b) = if a == 0 {
                                    (0, 0, 0)
                                } else {
                                    let af = a as f32 / 255.0;
                                    (
                                        (chunk[0] as f32 / af).round().min(255.0) as u8,
                                        (chunk[1] as f32 / af).round().min(255.0) as u8,
                                        (chunk[2] as f32 / af).round().min(255.0) as u8,
                                    )
                                };
                                rgba.put_pixel((i % 64) as u32, (i / 64) as u32, image::Rgba([r, g, b, a]));
                            }
                            Some(rgba)
                        })
                    } else {
                        image::load_from_memory(&raw)
                            .ok()
                            .map(|img| img.resize_exact(64, 64, FilterType::Lanczos3).to_rgba8())
                    };
                    if let Some(rgba) = decoded_rgba {
                        let mut rgb = image::RgbImage::new(64, 64);
                        for (x, y, px) in rgba.enumerate_pixels() {
                            let a = px[3] as f32 / 255.0;
                            let r = (px[0] as f32 * a + 13.0 * (1.0 - a)).round() as u8;
                            let g = (px[1] as f32 * a + 10.0 * (1.0 - a)).round() as u8;
                            let b = (px[2] as f32 * a + 16.0 * (1.0 - a)).round() as u8;
                            rgb.put_pixel(x, y, image::Rgb([r, g, b]));
                        }
                        let mut out = Cursor::new(Vec::new());
                        let mut enc = JpegEncoder::new_with_quality(&mut out, 90);
                        if enc.encode_image(&DynamicImage::ImageRgb8(rgb)).is_ok() {
                            let jpg = out.into_inner();
                            let _ = fs::write(&cache_file, &jpg);
                            return Some(jpg);
                        }
                    }
                }
            }
            Err(_) if attempt < 2 => {
                std::thread::sleep(Duration::from_millis(250 * (attempt as u64 + 1)));
            }
            Err(_) => {}
        }
    }
    None
}

/// Resolve one of the 25 original DBT affix keys (`aug_icon_index` 167..191) to its
/// local deterministic vector SVG under `assets/icons/original_affixes/`.
fn original_affix_svg_path(repo_root: &Path, key: &str) -> Option<PathBuf> {
    let stem = key
        .strip_prefix("item_dark_carnival_affix_event_npc_")
        .or_else(|| key.strip_prefix("item_dark_carnival_affix_"))?;
    let p = repo_root
        .join("assets/icons/original_affixes")
        .join(format!("{stem}.svg"));
    p.is_file().then_some(p)
}

/// Rasterize a local deterministic SVG to 64x64 JPEG (quality 90) over `#0D0A10`.
fn render_local_svg_to_jpg64(svg_path: &Path) -> Result<Vec<u8>, String> {
    let raw = fs::read(svg_path)
        .map_err(|e| format!("read {}: {e}", svg_path.display()))?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&raw, &opt)
        .map_err(|e| format!("parse SVG {}: {e}", svg_path.display()))?;
    let sz = tree.size();
    if sz.width() <= 0.0 || sz.height() <= 0.0 {
        return Err(format!("invalid SVG dimensions in {}", svg_path.display()));
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64)
        .ok_or_else(|| "alloc 64x64 pixmap".to_string())?;
    let scale = (64.0 / sz.width()).min(64.0 / sz.height());
    let tx = (64.0 - sz.width() * scale) * 0.5;
    let ty = (64.0 - sz.height() * scale) * 0.5;
    let xf = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, xf, &mut pixmap.as_mut());

    let mut rgb = image::RgbImage::new(64, 64);
    for (i, chunk) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
        let a = chunk[3] as f32 / 255.0;
        let (r, g, b) = if chunk[3] == 0 {
            (13u8, 10u8, 16u8)
        } else {
            // tiny_skia outputs premultiplied RGBA; composite directly over #0D0A10
            (
                (chunk[0] as f32 + 13.0 * (1.0 - a)).round().min(255.0) as u8,
                (chunk[1] as f32 + 10.0 * (1.0 - a)).round().min(255.0) as u8,
                (chunk[2] as f32 + 16.0 * (1.0 - a)).round().min(255.0) as u8,
            )
        };
        rgb.put_pixel((i % 64) as u32, (i / 64) as u32, image::Rgb([r, g, b]));
    }
    let mut out = Cursor::new(Vec::new());
    let mut enc = JpegEncoder::new_with_quality(&mut out, 90);
    enc.encode_image(&DynamicImage::ImageRgb8(rgb))
        .map_err(|e| format!("encode jpg for {}: {e}", svg_path.display()))?;
    Ok(out.into_inner())
}

/// Bake real official ability, souvenir, and original DBT affix icons
/// into `assets/midway_aug_icons.bin` (`FPA1`) and patch `aug_icon_index` into `assets/midway_data.json`.
pub fn cmd_bake_aug_icons(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut src_root = std::env::var("DBT_MOM_SRC")
        .or_else(|_| std::env::var("FULCRUM_MOM_SRC"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| repo_root.join("xtask/data/mom-upstream"));
    let mut skip_download = false;
    let mut patch_original_affixes = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--src" => {
                if let Some(p) = args.get(i + 1) {
                    src_root = PathBuf::from(p);
                    i += 2;
                    continue;
                }
            }
            "--offline" => {
                skip_download = true;
            }
            "--patch-original-affixes" => {
                patch_original_affixes = true;
            }
            _ => {}
        }
        i += 1;
    }

    if patch_original_affixes {
        let assets_dir = repo_root.join("assets");
        let data_path = assets_dir.join("midway_data.json");
        let raw_data = fs::read(&data_path)
            .map_err(|e| format!("read {}: {e}", data_path.display()))?;
        let midway_data: MidwayData = serde_json::from_slice(&raw_data)
            .map_err(|e| format!("parse {}: {e}", data_path.display()))?;

        let atlas_path = assets_dir.join("midway_aug_icons.bin");
        let existing_bytes = fs::read(&atlas_path)
            .map_err(|e| format!("read {}: {e}", atlas_path.display()))?;
        let existing_atlas = PortraitAtlas::parse(&existing_bytes)
            .map_err(|e| format!("parse {}: {e}", atlas_path.display()))?;
        let mut entries_map: BTreeMap<u16, Vec<u8>> = existing_atlas
            .entries()
            .map(|(id, b)| (id, b.to_vec()))
            .collect();

        let mut patched = 0usize;
        for (key, &icon_id) in &midway_data.aug_icon_index {
            if let Some(svg_path) = original_affix_svg_path(repo_root, key) {
                let jpg = render_local_svg_to_jpg64(&svg_path)?;
                entries_map.insert(icon_id, jpg);
                patched += 1;
            }
        }
        if patched != 25 {
            return Err(format!("Expected to patch 25 original affix icons, got {patched}"));
        }
        let atlas_entries: Vec<(u16, Vec<u8>)> = entries_map.into_iter().collect();
        let new_atlas = encode_atlas(&atlas_entries)?;
        fs::write(&atlas_path, &new_atlas)
            .map_err(|e| format!("write {}: {e}", atlas_path.display()))?;
        println!(
            "Patched {patched} original affix SVGs (id=167..191) into {} ({} total entries, {:.1} KB)",
            atlas_path.display(),
            atlas_entries.len(),
            new_atlas.len() as f64 / 1024.0
        );
        return Ok(());
    }

    let manifest_path = src_root.join("data/icons_manifest.json");
    let manifest_text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Failed to read {}: {e}", manifest_path.display()))?;
    let icons_v: Value = serde_json::from_str(&manifest_text)
        .map_err(|e| format!("Invalid JSON {}: {e}", manifest_path.display()))?;

    // Collect deterministic sorted list of (key, rel_path) across abilities, souvenirs, item_affixes, event_affixes, and ui.eldritch.
    let mut ordered: BTreeMap<String, String> = BTreeMap::new();
    for section in ["abilities", "souvenirs", "item_affixes", "event_affixes"] {
        if let Some(obj) = icons_v.get(section).and_then(|v| v.as_object()) {
            for (k, v) in obj {
                if let Some(rel) = v.as_str().filter(|s| !s.is_empty()) {
                    ordered.insert(k.clone(), rel.to_string());
                }
            }
        }
    }
    if let Some(rel) = icons_v
        .get("ui")
        .and_then(|u| u.get("eldritch"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        ordered.insert("eldritch".to_string(), rel.to_string());
    }

    let jobs: Vec<(usize, String, String)> = ordered
        .into_iter()
        .enumerate()
        .map(|(idx, (k, rel))| (idx, k, rel))
        .collect();

    let cache_dir = repo_root.join("target").join("midway_aug_icon_cache");
    let _ = fs::create_dir_all(&cache_dir);

    let fetched: std::sync::Mutex<Vec<Option<Vec<u8>>>> =
        std::sync::Mutex::new(vec![None; jobs.len()]);
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let workers = if skip_download { 1 } else { 12 };

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                let agent = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(8))
                    .timeout_read(Duration::from_secs(15))
                    .build();
                loop {
                    let i = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let (idx, ref key, ref rel) = jobs[i];
                    let res = if let Some(svg_path) = original_affix_svg_path(repo_root, key) {
                        render_local_svg_to_jpg64(&svg_path).ok()
                    } else if skip_download {
                        let safe_name = key.replace(['/', '\\', ':'], "_");
                        let cf = cache_dir.join(format!("{safe_name}.jpg"));
                        fs::read(&cf).ok().filter(|b| b.len() > 150)
                    } else {
                        fetch_or_cache_square_icon(&agent, &cache_dir, key, rel)
                    };
                    if let Some(bytes) = res {
                        fetched.lock().unwrap()[idx] = Some(bytes);
                    }
                }
            });
        }
    });

    let mut fetched = fetched.into_inner().unwrap();
    let mut aug_icon_index: BTreeMap<String, u16> = BTreeMap::new();
    let mut atlas_entries: Vec<(u16, Vec<u8>)> = Vec::with_capacity(jobs.len());
    let mut missing: Vec<String> = Vec::new();
    let mut next_id = 1u16;

    for (idx, key, _rel) in jobs {
        if let Some(bytes) = fetched[idx].take() {
            let icon_id = next_id;
            next_id = next_id.checked_add(1).ok_or("too many aug icons for u16")?;
            aug_icon_index.insert(key, icon_id);
            atlas_entries.push((icon_id, bytes));
        } else {
            missing.push(key);
        }
    }

    let assets_dir = repo_root.join("assets");
    let atlas_bytes = encode_atlas(&atlas_entries)?;
    let atlas_path = assets_dir.join("midway_aug_icons.bin");
    fs::write(&atlas_path, &atlas_bytes)
        .map_err(|e| format!("write {}: {e}", atlas_path.display()))?;

    // Patch aug_icon_index into existing assets/midway_data.json without disturbing mined data.
    let data_path = assets_dir.join("midway_data.json");
    let raw_data = fs::read(&data_path)
        .map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let mut midway_data: MidwayData = serde_json::from_slice(&raw_data)
        .map_err(|e| format!("parse {}: {e}", data_path.display()))?;
    midway_data.aug_icon_index = aug_icon_index;
    let updated_json = serde_json::to_vec(&midway_data)
        .map_err(|e| format!("serialize midway_data: {e}"))?;
    fs::write(&data_path, &updated_json)
        .map_err(|e| format!("write {}: {e}", data_path.display()))?;

    // Also patch official generic recipe scroll icon (`ui.recipe`) into assets/midway_items.bin
    // at RECIPE_SCROLL_ICON_ID without disturbing existing item icons or mined midway_data.json.
    if let Some(rel) = icons_v
        .get("ui")
        .and_then(|u| u.get("recipe"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        let item_cache_dir = repo_root.join("target").join("midway_icon_cache");
        let _ = fs::create_dir_all(&item_cache_dir);
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout_read(Duration::from_secs(12))
            .build();
        let recipe_jpg = if skip_download {
            let cf = item_cache_dir.join("ui_recipe.jpg");
            fs::read(&cf).ok().filter(|b| b.len() > 200)
        } else {
            fetch_or_cache_icon(&agent, &item_cache_dir, "ui_recipe", Some(rel))
        };
        let recipe_jpg = recipe_jpg.ok_or_else(|| format!("Failed to fetch ui.recipe ({rel})"))?;
        let items_bin_path = assets_dir.join("midway_items.bin");
        let existing_bytes = fs::read(&items_bin_path)
            .map_err(|e| format!("read {}: {e}", items_bin_path.display()))?;
        let existing_atlas = PortraitAtlas::parse(&existing_bytes)
            .map_err(|e| format!("parse {}: {e}", items_bin_path.display()))?;
        let mut item_entries: Vec<(u16, Vec<u8>)> = existing_atlas
            .entries()
            .filter(|(id, _)| *id != RECIPE_SCROLL_ICON_ID)
            .map(|(id, bytes)| (id, bytes.to_vec()))
            .collect();
        item_entries.sort_by_key(|(id, _)| *id);
        item_entries.push((RECIPE_SCROLL_ICON_ID, recipe_jpg));
        let new_items_bin = encode_atlas(&item_entries)?;
        fs::write(&items_bin_path, &new_items_bin)
            .map_err(|e| format!("write {}: {e}", items_bin_path.display()))?;
        println!(
            "Patched ui.recipe (id={RECIPE_SCROLL_ICON_ID}) into {} ({} entries, {:.1} KB)",
            items_bin_path.display(),
            item_entries.len(),
            new_items_bin.len() as f64 / 1024.0
        );
    }

    println!(
        "Baked {} official ability/souvenir/item-affix icons ({} missing)\n  -> {} ({:.1} KB)\n  -> patched aug_icon_index in {} ({:.1} KB)",
        atlas_entries.len(),
        missing.len(),
        atlas_path.display(),
        atlas_bytes.len() as f64 / 1024.0,
        data_path.display(),
        updated_json.len() as f64 / 1024.0,
    );
    if !missing.is_empty() {
        eprintln!("Missing ({}): {:?}", missing.len(), &missing[..missing.len().min(10)]);
    }
    Ok(())
}

struct OfficialItemMeta {
    active: bool,
    is_toggle: bool,
    behavior: String,
    mana_cost: f32,
    has_passive_cd: bool,
    is_aoe_scalable: bool,
    stats: ItemStats,
    stat_passive_gold_value: f32,
}

fn parse_last_num_str(s: &str) -> Option<f32> {
    s.split_whitespace()
        .filter_map(|t| t.trim_end_matches('%').parse::<f32>().ok())
        .rfind(|v| v.is_finite())
}

fn parse_kv_f32(vals: &serde_json::Map<String, Value>, keys: &[&str]) -> f32 {
    for &k in keys {
        if let Some(v) = vals.get(k) {
            let inner = v.as_object().and_then(|o| o.get("value")).unwrap_or(v);
            if let Some(f) = inner.as_f64() {
                return f as f32;
            }
            if let Some(s) = inner.as_str() {
                if let Some(f) = parse_last_num_str(s) {
                    return f;
                }
            }
        }
    }
    0.0
}

fn extract_item_official_meta(id: &str, raw: &Value) -> OfficialItemMeta {
    let behavior = raw["behavior"].as_str().unwrap_or("").trim().to_string();
    let desc_en = raw["description_en"].as_str().unwrap_or("");
    let cooldown = raw["cooldown"]
        .as_f64()
        .or_else(|| {
            raw["cooldown"].as_str().and_then(|s| {
                s.split_whitespace()
                    .filter_map(|t| t.parse::<f64>().ok())
                    .rfind(|v| *v > 0.0)
            })
        })
        .unwrap_or(0.0) as f32;
    let mana_cost = raw["mana_cost"]
        .as_f64()
        .or_else(|| {
            raw["mana_cost"].as_str().and_then(|s| {
                s.split_whitespace()
                    .filter_map(|t| t.parse::<f64>().ok())
                    .rfind(|v| *v > 0.0)
            })
        })
        .unwrap_or(0.0) as f32;

    let has_active_beh = behavior.contains("NO_TARGET")
        || behavior.contains("UNIT_TARGET")
        || behavior.contains("POINT");
    let is_beh_toggle = behavior.contains("TOGGLE");
    let is_beh_pure_passive =
        behavior.contains("PASSIVE") && !has_active_beh && !is_beh_toggle;
    let has_active_desc = desc_en.contains("Active:") || desc_en.contains("Use:");
    let has_toggle_desc = desc_en.contains("Toggle:");

    let is_toggle = if is_beh_toggle {
        true
    } else if is_beh_pure_passive {
        false
    } else {
        has_toggle_desc && !has_active_desc
    };
    let active = if is_beh_pure_passive || is_toggle {
        false
    } else if has_active_beh {
        true
    } else {
        has_active_desc
    };
    let has_passive_cd = !active && !is_toggle && cooldown > 0.0;

    let empty_map = serde_json::Map::new();
    let vals = raw
        .get("values")
        .and_then(|v| v.as_object())
        .unwrap_or(&empty_map);

    let is_aoe_scalable = vals.values().any(|v| {
        v.as_object()
            .and_then(|o| o.get("affected_by_aoe_increase"))
            .is_some_and(|flag| {
                flag.as_str() == Some("1") || flag.as_i64() == Some(1) || flag.as_bool() == Some(true)
            })
    });

    let bonus_atk_dmg = parse_kv_f32(vals, &["bonus_attack_damage"]);
    let bonus_dmg = parse_kv_f32(vals, &["bonus_damage", "damage_bonus"]);
    let mut proc_bonus_dps_gold = 0.0f32;
    let mut dagon_nuke_util_gold = 0.0f32;
    let damage = if id.starts_with("item_dagon") {
        let nuke_dmg = parse_kv_f32(vals, &["damage"]);
        dagon_nuke_util_gold += nuke_dmg * 3.2;
        0.0
    } else if bonus_atk_dmg > 0.0 && bonus_dmg > 0.0 {
        let kv_cd = parse_kv_f32(vals, &["passive_cooldown", "cooldown"]);
        let cd = if kv_cd > 0.0 { kv_cd } else { cooldown }.max(1.0);
        proc_bonus_dps_gold += (bonus_dmg / cd) * 18.0;
        bonus_atk_dmg
    } else if bonus_atk_dmg > 0.0 {
        bonus_atk_dmg
    } else if bonus_dmg > 0.0 {
        bonus_dmg
    } else if !active {
        parse_kv_f32(vals, &["damage"])
    } else {
        0.0
    };
    let str_ = parse_kv_f32(vals, &["bonus_strength", "bonus_str", "strength"]);
    let agi = parse_kv_f32(vals, &["bonus_agility", "bonus_agi", "agility"]);
    let int_ = parse_kv_f32(
        vals,
        &["bonus_intellect", "bonus_intelligence", "bonus_int", "intellect"],
    );
    let selected_stat = parse_kv_f32(vals, &["bonus_selected_stat"]);
    let all_stats =
        parse_kv_f32(vals, &["bonus_all_stats", "bonus_stats"]) + selected_stat * 0.5;
    let attack_speed = parse_kv_f32(vals, &["bonus_attack_speed", "attack_speed"]);
    let armor = parse_kv_f32(vals, &["bonus_armor", "armor_bonus", "armor"]);
    let magic_resist = parse_kv_f32(
        vals,
        &[
            "bonus_magical_armor",
            "magical_resistance",
            "magic_resistance",
            "bonus_magic_resist",
        ],
    );
    let health = parse_kv_f32(vals, &["bonus_health", "bonus_hp"]);
    let mana = parse_kv_f32(vals, &["bonus_mana"]);
    let health_regen = parse_kv_f32(
        vals,
        &[
            "bonus_health_regen",
            "bonus_hp_regen",
            "bonus_regen",
            "health_regen",
            "hp_regen",
        ],
    );
    let mana_regen = parse_kv_f32(vals, &["bonus_mana_regen", "mana_regen"]);
    let move_speed = parse_kv_f32(
        vals,
        &[
            "bonus_movement_speed",
            "bonus_movement_speed_melee",
            "bonus_move_speed",
            "movement_speed",
        ],
    );
    let move_speed_pct = parse_kv_f32(
        vals,
        &["movement_speed_percent_bonus", "bonus_movement_speed_pct"],
    );
    let evasion = parse_kv_f32(vals, &["bonus_evasion", "evasion"]);
    let spell_amp = parse_kv_f32(vals, &["spell_amp", "spell_damage_amp"]);
    let cast_range = parse_kv_f32(vals, &["cast_range_bonus"]);
    let status_resist = parse_kv_f32(vals, &["status_resistance"]);
    let lifesteal = parse_kv_f32(vals, &["lifesteal_percent", "lifesteal_aura"]);
    let spell_lifesteal = parse_kv_f32(vals, &["spell_lifesteal", "spell_lifesteal_aura"]);
    let manacost_reduction = parse_kv_f32(vals, &["manacost_reduction"]);
    let cooldown_reduction = parse_kv_f32(vals, &["bonus_cooldown", "cooldown_reduction"]);
    let crit_chance = parse_kv_f32(vals, &["crit_chance"]);
    let crit_mult = parse_kv_f32(vals, &["crit_multiplier"]);
    let aura_neg_armor = parse_kv_f32(vals, &["aura_negative_armor"]);
    let corruption_armor = parse_kv_f32(vals, &["corruption_armor"]).abs()
        + if aura_neg_armor < 0.0 {
            aura_neg_armor.abs()
        } else {
            0.0
        };

    // Scaling passive DPS gold value (scales with `item_stat_bonus` +25%/50%/75%/100% stats & passives!)
    let crit_gold = if crit_chance > 0.0 && crit_mult > 100.0 {
        (crit_chance / 100.0) * (crit_mult - 100.0) * 105.0
    } else {
        0.0
    };
    let corr_gold = corruption_armor * 240.0;
    let cleave = parse_kv_f32(vals, &["cleave_damage_percent"]);
    let chain_c = parse_kv_f32(vals, &["chain_chance"]);
    let chain_d = parse_kv_f32(vals, &["chain_damage"]);
    let aura_dmg = parse_kv_f32(vals, &["aura_damage"]);
    let damage_aura_pct = parse_kv_f32(vals, &["damage_aura"]);
    let proc_dmg = parse_kv_f32(
        vals,
        &[
            "proc_damage_heroes",
            "bonus_chance_damage",
            "bash_damage",
            "proc_damage",
            "certain_strike_damage",
        ],
    );
    let mut proc_ch = parse_kv_f32(vals, &["bonus_chance", "bash_chance_melee", "proc_chance"]);
    if proc_dmg > 0.0 && proc_ch <= 0.0 {
        proc_ch = 25.0;
    }
    let mut extra_dps = proc_bonus_dps_gold
        + cleave * 24.0
        + (chain_c / 100.0) * chain_d * 30.0
        + aura_dmg * 32.0
        + damage_aura_pct * 28.0
        + (proc_ch / 100.0) * proc_dmg * 25.0;
    if matches!(id, "item_echo_sabre" | "item_harpoon") {
        extra_dps += 1100.0;
    }
    let mut extra_util = dagon_nuke_util_gold;

    // High-tier weapon & caster passives
    let proc_dmg_pct = parse_kv_f32(vals, &["proc_dmg_pct"]);
    let poison_base_damage = parse_kv_f32(vals, &["poison_base_damage"]);
    extra_dps += proc_dmg_pct * 32.0 + poison_base_damage * 15.0;

    let static_damage = parse_kv_f32(vals, &["static_damage"]);
    let static_strikes = parse_kv_f32(vals, &["static_strikes"]);
    if static_damage > 0.0 && static_strikes > 0.0 {
        extra_dps += static_damage * static_strikes.min(4.0) * 1.5;
    }

    let int_dmg_mult = parse_kv_f32(vals, &["int_damage_multiplier"]);
    if int_dmg_mult > 0.0 {
        extra_dps += int_dmg_mult * 2200.0;
        if parse_kv_f32(vals, &["slow"]) > 0.0 {
            extra_util += 350.0;
        }
    }

    let melee_attack_range = parse_kv_f32(vals, &["melee_attack_range"]);
    if melee_attack_range > 0.0 {
        extra_dps += 1400.0;
    }
    let maim_slow_movement = parse_kv_f32(vals, &["maim_slow_movement"]);
    extra_util += maim_slow_movement * 15.0;

    let silence_damage_percent = parse_kv_f32(vals, &["silence_damage_percent"]);
    extra_dps += silence_damage_percent * 35.0;

    let cc_immune_damage = parse_kv_f32(vals, &["cc_immune_damage"]);
    let burn_dps = parse_kv_f32(vals, &["burn_dps"]);
    extra_dps += cc_immune_damage * 5.0 + burn_dps * 20.0;

    let spell_amp_debuff = parse_kv_f32(vals, &["spell_amp_debuff"]);
    extra_util += spell_amp_debuff * 20.0;

    let bonus_spell_damage = parse_kv_f32(vals, &["bonus_spell_damage"]);
    let attack_damage_pct = parse_kv_f32(vals, &["attack_damage_pct"]);
    extra_dps += bonus_spell_damage * 7.0 + attack_damage_pct * 22.0;

    let berserk_bonus_as = parse_kv_f32(vals, &["berserk_bonus_attack_speed"]);
    let vengeance_bonus_dmg = parse_kv_f32(vals, &["vengeance_bonus_damage"]);
    let vengeance_bonus_armor = parse_kv_f32(vals, &["vengeance_bonus_armor"]);
    let bonus_dmg_range = parse_kv_f32(vals, &["bonus_damage_range"]);
    extra_dps += berserk_bonus_as * 20.0 + vengeance_bonus_dmg * 30.0 + bonus_dmg_range * 25.0;
    extra_util += vengeance_bonus_armor * 50.0;

    let unholy_bonus_dmg = parse_kv_f32(vals, &["unholy_bonus_damage"]);
    let unholy_bonus_str = parse_kv_f32(vals, &["unholy_bonus_strength"]);
    let unholy_bonus_armor = parse_kv_f32(vals, &["unholy_bonus_armor"]);
    extra_dps += unholy_bonus_dmg * 28.0;
    extra_util += unholy_bonus_str * 20.0 + unholy_bonus_armor * 50.0;

    let target_as = parse_kv_f32(vals, &["target_attack_speed"]);
    let target_armor = parse_kv_f32(vals, &["target_armor"]);
    let barrier_block = parse_kv_f32(vals, &["barrier_block"]);
    extra_dps += target_as * 15.0;
    extra_util += barrier_block * 2.2 + target_armor * 80.0;

    let pct_str_dps = parse_kv_f32(vals, &["pct_str_damage_per_second"]);
    extra_dps += pct_str_dps * 18.0;

    let burn_dps_units = parse_kv_f32(vals, &["burn_dps_units"]);
    extra_dps += burn_dps_units * 30.0;

    if parse_kv_f32(vals, &["unholy_lifesteal_percent"]) > 0.0 {
        extra_util += 1100.0;
    }

    let passive_dps_gold = crit_gold + corr_gold + extra_dps;

    let atk_rng = parse_kv_f32(vals, &["base_attack_range", "attack_range_bonus", "bonus_attack_range"]);
    let aura_arm =
        parse_kv_f32(vals, &["aura_positive_armor", "bonus_aoe_armor", "armor_aura"]).abs();
    let aura_as = parse_kv_f32(vals, &["aura_attack_speed"]).abs();
    let aura_hr = parse_kv_f32(vals, &["aura_health_regen"]);
    let aura_mr = parse_kv_f32(vals, &["aura_mana_regen", "mana_regen_aura"]);
    let block = parse_kv_f32(vals, &["block_damage_melee"]);
    let hp_amp = parse_kv_f32(vals, &["hp_regen_amp"]);
    let mp_amp = parse_kv_f32(vals, &["mana_regen_multiplier"]);
    let rest_red = parse_kv_f32(vals, &["restoration_reduction"]);
    let passive_util_gold = extra_util
        + atk_rng * 5.0
        + aura_arm * 140.0
        + aura_as * 20.0
        + aura_hr * 80.0
        + aura_mr * 140.0
        + block * 15.0
        + hp_amp * 20.0
        + mp_amp * 20.0
        + rest_red * 18.0;

    let stats = ItemStats {
        damage,
        str_,
        agi,
        int_,
        all_stats,
        attack_speed,
        armor,
        magic_resist,
        health,
        mana,
        health_regen,
        mana_regen,
        move_speed,
        move_speed_pct,
        evasion,
        spell_amp,
        cast_range,
        status_resist,
        lifesteal,
        spell_lifesteal,
        manacost_reduction,
        cooldown_reduction,
        crit_chance,
        crit_mult,
        corruption_armor,
        passive_dps_gold,
        passive_util_gold,
    };
    let stat_passive_gold_value = (stats.general_gold_value() * 10.0).round() / 10.0;

    OfficialItemMeta {
        active,
        is_toggle,
        behavior,
        mana_cost,
        has_passive_cd,
        is_aoe_scalable,
        stats,
        stat_passive_gold_value,
    }
}

/// Patch all 199 `MidwayItem` records in `assets/midway_data.json` from official
/// `src/core/midway/mom_data/items.json` without disturbing mined archetype/visitor data.
pub fn cmd_bake_item_stats(repo_root: &Path) -> Result<(), String> {
    let items_path = repo_root.join("src/core/midway/mom_data/items.json");
    let items_text = fs::read_to_string(&items_path)
        .map_err(|e| format!("read {}: {e}", items_path.display()))?;
    let raw_items: Vec<Value> = serde_json::from_str(&items_text)
        .map_err(|e| format!("parse {}: {e}", items_path.display()))?;
    let by_id: HashMap<String, Value> = raw_items
        .into_iter()
        .filter_map(|v| {
            let id = v.get("id")?.as_str()?.to_string();
            Some((id, v))
        })
        .collect();

    let data_path = repo_root.join("assets/midway_data.json");
    let raw_data = fs::read(&data_path)
        .map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let mut midway_data: MidwayData = serde_json::from_slice(&raw_data)
        .map_err(|e| format!("parse {}: {e}", data_path.display()))?;

    let mut matched = 0usize;
    let mut fixed_passive_flags = 0usize;
    let mut passive_cd_count = 0usize;
    let mut aoe_count = 0usize;

    for it in &mut midway_data.items {
        let Some(raw) = by_id.get(&it.id) else {
            return Err(format!("Item `{}` missing from mom_data/items.json!", it.id));
        };
        let meta = extract_item_official_meta(&it.id, raw);
        if it.active && !meta.active && !meta.is_toggle {
            fixed_passive_flags += 1;
        }
        it.active = meta.active;
        it.is_toggle = meta.is_toggle;
        it.behavior = meta.behavior;
        it.mana_cost = meta.mana_cost;
        it.has_passive_cd = meta.has_passive_cd;
        it.is_aoe_scalable = meta.is_aoe_scalable;
        it.stats = meta.stats;
        it.stat_passive_gold_value = meta.stat_passive_gold_value;
        if it.has_passive_cd {
            passive_cd_count += 1;
        }
        if it.is_aoe_scalable {
            aoe_count += 1;
        }
        matched += 1;
    }

    let updated_json = serde_json::to_vec(&midway_data)
        .map_err(|e| format!("serialize midway_data: {e}"))?;
    fs::write(&data_path, &updated_json)
        .map_err(|e| format!("write {}: {e}", data_path.display()))?;
    println!(
        "Baked official stats & passives for {matched}/{} items -> {} ({:.1} KB)\n  fixed_passive_active_flags={fixed_passive_flags}, has_passive_cd={passive_cd_count}, is_aoe_scalable={aoe_count}",
        midway_data.items.len(),
        data_path.display(),
        updated_json.len() as f64 / 1024.0
    );
    Ok(())
}
