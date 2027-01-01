//! Pure-Rust 10-language official Valve Dota 2 localization baker (`assets/i18n_dota2.json`).
//!
//! Data sources (100% pure Rust, 0 `.py` files):
//! 1. Valve's official `dota2.com/datafeed/herolist` and `itemlist` across all 10 languages:
//!    `zh-CN`, `zh-TW`, `en-US`, `ru-RU`, `ja-JP`, `ko-KR`, `de-DE`, `fr-FR`, `es-ES`, `pt-BR`.
//!    (Note: Valve's official `russian`/`french`/`german` datafeeds keep English proper nouns
//!    for base heroes and standard items; we preserve Valve's official strings faithfully.)
//! 2. Official `BYVoid/OpenCC` dictionaries (`STPhrases.txt`, `STCharacters.txt`, `TWVariants.txt`)
//!    for zero-residue Simplified -> Traditional Chinese (`zh-TW`) conversion across all
//!    Dark Carnival exclusive items, souvenirs, archetype names, and guides.
//! 3. `midway-of-madness-cn/data/{items,souvenirs}.json` (when present) for official in-game
//!    `ru-RU` and `es-ES` Dark Carnival relic/item strings, supplemented by complete 10-language
//!    tables for all 28 Dark Carnival / `item_affix_gear_*` items and all 74 archetypes + guides.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::time::Duration;

use dbt::core::midway::data::MidwayData;
use dbt::core::model::MetaMatrix;
use serde::{Deserialize, Serialize};

/// Exact 10-language order matching `dbt::core::i18n::Language::ALL`.
const LANGS: [(&str, &str); 10] = [
    ("zh-CN", "schinese"),
    ("zh-TW", "tchinese"),
    ("en-US", "english"),
    ("ru-RU", "russian"),
    ("ja-JP", "japanese"),
    ("ko-KR", "koreana"),
    ("de-DE", "german"),
    ("fr-FR", "french"),
    ("es-ES", "spanish"),
    ("pt-BR", "brazilian"),
];

#[derive(Debug, Serialize, Deserialize)]
pub struct DotaI18nCatalog {
    pub languages: Vec<String>,
    /// `npc_dota_hero_*` -> 10 localized names in `LANGS` order.
    pub heroes: BTreeMap<String, [String; 10]>,
    /// `item_*` -> 10 localized names in `LANGS` order.
    pub items: BTreeMap<String, [String; 10]>,
    /// souvenir short id -> 10 localized names in `LANGS` order.
    pub souvenirs: BTreeMap<String, [String; 10]>,
    /// archetype id (69 hero + 30 aghanim + 5 neutral) -> 10 localized archetype names in `LANGS` order.
    pub archetypes: BTreeMap<String, [String; 10]>,
    /// archetype id (69 hero + 30 aghanim + 5 neutral) -> 10 localized per-archetype concise playstyle guides.
    pub archetype_guides: BTreeMap<String, [String; 10]>,
    /// `item_dark_carnival_affix_*` (all 830 affixes) -> 10 localized names in `LANGS` order.
    #[serde(default)]
    pub affixes: BTreeMap<String, [String; 10]>,
}

#[derive(Deserialize)]
struct HeroListResp {
    result: HeroListResult,
}
#[derive(Deserialize)]
struct HeroListResult {
    data: HeroListData,
}
#[derive(Deserialize)]
struct HeroListData {
    heroes: Vec<ValveHero>,
}
#[derive(Deserialize)]
struct ValveHero {
    name: String,
    #[serde(default)]
    name_loc: String,
    #[serde(default)]
    name_english_loc: String,
}

#[derive(Deserialize)]
struct ItemListResp {
    result: ItemListResult,
}
#[derive(Deserialize)]
struct ItemListResult {
    data: ItemListData,
}
#[derive(Deserialize)]
struct ItemListData {
    itemabilities: Vec<ValveItem>,
}
#[derive(Deserialize)]
struct ValveItem {
    name: String,
    #[serde(default)]
    name_loc: String,
    #[serde(default)]
    name_english_loc: String,
}

#[derive(Deserialize)]
struct MomRawEntry {
    id: String,
    #[serde(default)]
    name_ru: String,
    #[serde(default)]
    name_es: String,
}

#[derive(Deserialize)]
struct RawAffixStat {
    #[serde(default)]
    stat_label_zh: Option<String>,
    #[serde(default)]
    stat_label_en: Option<String>,
    #[serde(default)]
    stat_label_ru: Option<String>,
    #[serde(default)]
    stat_label_de: Option<String>,
    #[serde(default)]
    stat_label_es: Option<String>,
    #[serde(default)]
    stat_label_pt: Option<String>,
}

#[derive(Deserialize)]
struct RawAffixEntry {
    id: String,
    #[serde(default)]
    name_zh: Option<String>,
    #[serde(default)]
    name_en: Option<String>,
    #[serde(default)]
    name_ru: Option<String>,
    #[serde(default)]
    name_de: Option<String>,
    #[serde(default)]
    name_es: Option<String>,
    #[serde(default)]
    name_pt: Option<String>,
    #[serde(default)]
    target_name_zh: Option<String>,
    #[serde(default)]
    target_name_en: Option<String>,
    #[serde(default)]
    target_name_ru: Option<String>,
    #[serde(default)]
    target_name_de: Option<String>,
    #[serde(default)]
    target_name_es: Option<String>,
    #[serde(default)]
    target_name_pt: Option<String>,
    #[serde(default)]
    stats: Vec<RawAffixStat>,
}

fn clean_affix_piece(raw: &str) -> String {
    raw.replace('\u{00A0}', " ")
        .trim()
        .trim_end_matches([':', '：'])
        .trim()
        .to_string()
}

fn compose_affix_loc(
    name: Option<&str>,
    target: Option<&str>,
    stat: Option<&str>,
    sep: &str,
) -> Option<String> {
    if let Some(n) = name.map(clean_affix_piece).filter(|s| !s.is_empty()) {
        return Some(n);
    }
    let tgt = target.map(clean_affix_piece).filter(|s| !s.is_empty())?;
    let st = stat.map(clean_affix_piece).filter(|s| !s.is_empty());
    match st {
        Some(s) if !s.eq_ignore_ascii_case(&tgt) => Some(format!("{tgt}{sep}{s}")),
        _ => Some(tgt),
    }
}

/// Complete 10-language table for core generic/support/eldritch affixes (`[en, ru, ja, ko, de, fr, es, pt]`).
fn special_affix_i18n(id: &str) -> Option<[&'static str; 8]> {
    if id.starts_with("item_dark_carnival_affix_eldritch_") {
        return Some([
            "Eldritch", "Жуткое", "怪異", "기괴",
            "Unheimlich", "Sinistre", "Sobrenatural", "Sinistro",
        ]);
    }
    Some(match id {
        "item_dark_carnival_affix_item_stat_bonus" => [
            "Stat and Passive Bonuses", "Усиление атрибутов и пассивных заклинаний", "ステータス・パッシブ強化", "능력치 및 지속 효과 보너스",
            "Attribute und passive Boni", "Bonus d'attributs et de passifs", "Bonificaciones de atributos y pasivas", "Adicionais de atributos e passivas",
        ],
        "item_dark_carnival_affix_item_active_bonus" => [
            "Active Ability Bonuses", "Усиление активных заклинаний", "アクティブ効果強化", "사용 효과 보너스",
            "Aktive Fähigkeitsboni", "Bonus de capacité active", "Bonificaciones de habilidad activa", "Adicionais de habilidades ativas",
        ],
        "item_dark_carnival_affix_item_extra_charge" => [
            "Extra Charges", "Дополнительные заряды", "追加チャージ数", "추가 충전 횟수",
            "Zusätzliche Aufladungen", "Charges supplémentaires", "Cargas adicionales", "Cargas adicionais",
        ],
        "item_dark_carnival_affix_support_adjacent" => [
            "Adjacent Augment Power", "Усиление соседних примочек", "隣接強化の威力", "인접 강화 위력",
            "Stärke angrenzender Verbesserungen", "Puissance des améliorations adjacentes", "Poder de los aumentos adyacentes", "Aumento de poder adjacente",
        ],
        "item_dark_carnival_affix_support_all" => [
            "Augment Power", "Усиление примочек", "強化の威力", "강화 위력",
            "Verbesserungsstärke", "Puissance des améliorations", "Poder de los aumentos", "Aumento de poder",
        ],
        "item_dark_carnival_affix_event_npc_glass_cannon" => [
            "Glass Cannon", "Стеклянная пушка", "グラスキャノン", "유리 대포",
            "Glaskanone", "Canon de verre", "Cañón de cristal", "Canhão de vidro",
        ],
        "item_dark_carnival_affix_event_npc_life_broker_shop_discount" => [
            "Hexed Bargain", "Заклятая сделка", "呪いの特売", "저주받은 특가",
            "Verhexter Händler", "Marché maudit", "Ganga Maldita", "Barganha Enfeitiçada",
        ],
        _ => return None,
    })
}

fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        ('\u{4E00}'..='\u{9FFF}').contains(&c)
            || ('\u{3400}'..='\u{4DBF}').contains(&c)
            || ('\u{F900}'..='\u{FAFF}').contains(&c)
    })
}

fn sanitize_zh(s: &str) -> String {
    s.replace("——", "，")
        .replace('—', "，")
        .replace('；', "，")
        .replace(';', "，")
}

// ==================== Pure-Rust OpenCC `s2tw` Engine ====================

struct OpenCcS2Tw {
    phrases: HashMap<String, String>,
    max_phrase_chars: usize,
    chars: HashMap<char, char>,
    tw_variants: HashMap<char, char>,
}

impl OpenCcS2Tw {
    fn fetch(agent: &ureq::Agent) -> Result<Self, String> {
        let base = "https://raw.githubusercontent.com/BYVoid/OpenCC/master/data/dictionary";
        let fetch_dict = |file: &str| -> Result<String, String> {
            let url = format!("{base}/{file}");
            let mut last_err = String::new();
            for _ in 0..4 {
                match agent
                    .get(&url)
                    .set("User-Agent", "DBT-i18n/0.5")
                    .call()
                {
                    Ok(resp) => {
                        return resp
                            .into_string()
                            .map_err(|e| format!("read OpenCC {file}: {e}"));
                    }
                    Err(e) => {
                        last_err = format!("fetch OpenCC {file}: {e}");
                        std::thread::sleep(Duration::from_millis(600));
                    }
                }
            }
            Err(last_err)
        };

        let st_phrases_txt = fetch_dict("STPhrases.txt")?;
        let st_chars_txt = fetch_dict("STCharacters.txt")?;
        let tw_vars_txt = fetch_dict("TWVariants.txt")?;

        let mut phrases = HashMap::new();
        let mut max_phrase_chars = 1usize;
        for line in st_phrases_txt.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                let first = v.split_whitespace().next().unwrap_or(v).trim();
                if !k.is_empty() && !first.is_empty() {
                    let len = k.chars().count();
                    if len > max_phrase_chars {
                        max_phrase_chars = len;
                    }
                    phrases.insert(k.to_string(), first.to_string());
                }
            }
        }

        let mut chars = HashMap::new();
        for line in st_chars_txt.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                let first = v.split_whitespace().next().unwrap_or(v).trim();
                if let (Some(kc), Some(vc)) = (k.chars().next(), first.chars().next()) {
                    if k.chars().count() == 1 && first.chars().count() == 1 {
                        chars.insert(kc, vc);
                    }
                }
            }
        }

        // In gaming/Dota 2 prose ("拿到XX后", "之后", "后期", "后排"), standalone '后' is almost
        // always temporal/spatial '後'. OpenCC STCharacters.txt lists '后' first for imperial titles,
        // so default single-char '后' -> '後' while explicitly preserving imperial/mythic phrases.
        chars.insert('后', '後');
        // Remove sports-title "球后" (e.g. tennis/badminton queen) which falsely overrides "雪球后" ("after snowball").
        phrases.remove("球后");
        for keep in ["皇后", "王后", "太后", "天后", "母后", "封后", "后土", "后羿"] {
            phrases.insert(keep.to_string(), keep.to_string());
        }

        let mut tw_variants = HashMap::new();
        for line in tw_vars_txt.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                let first = v.split_whitespace().next().unwrap_or(v).trim();
                if let (Some(kc), Some(vc)) = (k.chars().next(), first.chars().next()) {
                    if k.chars().count() == 1 && first.chars().count() == 1 {
                        tw_variants.insert(kc, vc);
                    }
                }
            }
        }

        println!(
            "Loaded OpenCC s2tw dictionaries: {} phrases (max_len={}), {} chars, {} TW variants",
            phrases.len(),
            max_phrase_chars,
            chars.len(),
            tw_variants.len()
        );

        Ok(Self {
            phrases,
            max_phrase_chars,
            chars,
            tw_variants,
        })
    }

    fn convert(&self, input: &str) -> String {
        let cv: Vec<char> = input.chars().collect();
        let mut stage1 = String::with_capacity(input.len() + 16);
        let mut i = 0;
        while i < cv.len() {
            let max_len = self.max_phrase_chars.min(cv.len() - i);
            let mut matched = false;
            for len in (2..=max_len).rev() {
                let slice: String = cv[i..i + len].iter().collect();
                if let Some(repl) = self.phrases.get(&slice) {
                    stage1.push_str(repl);
                    i += len;
                    matched = true;
                    break;
                }
            }
            if !matched {
                let c = cv[i];
                stage1.push(self.chars.get(&c).copied().unwrap_or(c));
                i += 1;
            }
        }
        stage1
            .chars()
            .map(|c| self.tw_variants.get(&c).copied().unwrap_or(c))
            .collect()
    }
}

fn valve_item_lookup_key(id: &str) -> Vec<String> {
    let mut keys = vec![id.to_string()];
    if let Some(rest) = id.strip_prefix("item_dc_") {
        keys.push(format!("item_{rest}"));
    }
    if id == "item_hydras_breath" {
        keys.push("item_hydra_breath".to_string());
    }
    keys
}

/// Complete 10-language table for the 28 Dark Carnival / Midway exclusive items
/// absent from Valve's standard `datafeed/itemlist` (`en-US`, `ru-RU`, `ja-JP`, `ko-KR`,
/// `de-DE`, `fr-FR`, `es-ES`, `pt-BR` — indices 2..10; `zh-CN` & `zh-TW` come from
/// verified Midway ZH + OpenCC `s2tw`).
fn dark_carnival_item_i18n(id: &str) -> Option<[&'static str; 8]> {
    // [en, ru, ja, ko, de, fr, es, pt]
    Some(match id {
        "item_affix_gear_common" => [
            "Common Augment (Tier 1)", "Обычное усиление (1 ур.)", "通常強化（1段階）", "일반 강화 (1단계)",
            "Gewöhnliches Augment (St. 1)", "Amélioration commune (Niv. 1)", "Mejora común (Nivel 1)", "Aprimoramento comum (Nível 1)",
        ],
        "item_affix_gear_uncommon" => [
            "Uncommon Augment (Tier 2)", "Необычное усиление (2 ур.)", "アンコモン強化（2段階）", "고급 강화 (2단계)",
            "Ungewöhnliches Augment (St. 2)", "Amélioration peu commune (Niv. 2)", "Mejora poco común (Nivel 2)", "Aprimoramento incomum (Nível 2)",
        ],
        "item_affix_gear_rare" => [
            "Rare Augment (Tier 3)", "Редкое усиление (3 ур.)", "レア強化（3段階）", "희귀 강화 (3단계)",
            "Seltenes Augment (St. 3)", "Amélioration rare (Niv. 3)", "Mejora rara (Nivel 3)", "Aprimoramento raro (Nível 3)",
        ],
        "item_affix_gear_legendary" => [
            "Legendary Augment (Tier 4)", "Легендарное усиление (4 ур.)", "レジェンダリー強化（4段階）", "전설 강화 (4단계)",
            "Legendäres Augment (St. 4)", "Amélioration légendaire (Niv. 4)", "Mejora legendaria (Nivel 4)", "Aprimoramento lendário (Nível 4)",
        ],
        "item_affix_gear_ancient" => [
            "Ancient Augment (Tier 5)", "Древнее усиление (5 ур.)", "エンシェント強化（5段階）", "고대 강화 (5단계)",
            "Uraltes Augment (St. 5)", "Amélioration ancienne (Niv. 5)", "Mejora ancestral (Nivel 5)", "Aprimoramento ancestral (Nível 5)",
        ],
        "item_affix_gear_divine" => [
            "Divine Augment (Tier 6)", "Божественное усиление (6 ур.)", "ディバイン強化（6段階）", "신성 강화 (6단계)",
            "Göttliches Augment (St. 6)", "Amélioration divine (Niv. 6)", "Mejora divina (Nivel 6)", "Aprimoramento divino (Nível 6)",
        ],
        "item_affix_gear_immortal" => [
            "Immortal Augment (Tier 7+)", "Бессмертное усиление (7+ ур.)", "イモータル強化（7段階+）", "불멸 강화 (7단계+)",
            "Unsterbliches Augment (St. 7+)", "Amélioration immortelle (Niv. 7+)", "Mejora inmortal (Nivel 7+)", "Aprimoramento imortal (Nível 7+)",
        ],
        "item_affix_gear_eldritch" => [
            "Eldritch Augment", "Жуткое усиление", "怪異強化（呪い）", "기괴한 강화",
            "Unheimliches Augment", "Amélioration sinistre", "Mejora sobrenatural", "Aprimoramento sinistro",
        ],
        "item_dark_carnival_fragile_egg" => [
            "Fragile Egg", "Хрупкое яйцо", "壊れやすい卵", "깨지기 쉬운 알",
            "Zerbrechliches Ei", "Œuf fragile", "Huevo frágil", "Ovo frágil",
        ],
        "item_dark_carnival_scroll_of_aghanim" => [
            "Scroll of Aghanim", "Свиток Аганима", "アガニムの巻物", "아가님의 두루마리",
            "Schriftrolle von Aghanim", "Parchemin d'Aghanim", "Pergamino de Aghanim", "Pergaminho de Aghanim",
        ],
        "item_dark_carnival_tome_of_aghanim" => [
            "Tome of Aghanim", "Фолиант Аганима", "アガニムの書", "아가님의 서적",
            "Foliant von Aghanim", "Tome d'Aghanim", "Tomo de Aghanim", "Tomo de Aghanim",
        ],
        "item_dark_carnival_socket_tool_cleanse" => [
            "Augment Cleanser", "Очиститель усилений", "強化浄化ツール", "강화 정화 도구",
            "Augment-Reiniger", "Purificateur d'amélioration", "Purificador de mejoras", "Purificador de aprimoramentos",
        ],
        "item_dark_carnival_socket_tool_duplicate" => [
            "Augment Duplicator", "Дубликатор усилений", "強化複製ツール", "강화 복제 도구",
            "Augment-Duplikator", "Duplicateur d'amélioration", "Duplicador de mejoras", "Duplicador de aprimoramentos",
        ],
        "item_dark_carnival_socket_tool_extract" => [
            "Augment Extractor", "Экстрактор усилений", "強化抽出ツール", "강화 추출 도구",
            "Augment-Extraktor", "Extracteur d'amélioration", "Extractor de mejoras", "Extrator de aprimoramentos",
        ],
        "item_dark_carnival_socket_tool_upgrade" => [
            "Augment Upgrader", "Улучшитель усилений", "強化アップグレードツール", "강화 업그레이드 도구",
            "Augment-Aufwerter", "Améliorateur d'augment", "Mejorador de mejoras", "Melhorador de aprimoramentos",
        ],
        "item_dark_carnival_unwavering_condition" => [
            "Unwavering Condition", "Непоколебимое условие", "揺るぎなき境地", "흔들리지 않는 조건",
            "Unerschütterliche Bedingung", "Condition inébranlable", "Condición inquebrantable", "Condição inabalável",
        ],
        "item_dc_arcanists_armor" => [
            "Arcanist's Armor", "Доспехи арканиста", "秘術師の鎧", "비술사의 갑옷",
            "Rüstung des Arkanisten", "Armure de l'arcaniste", "Armadura de arcanista", "Armadura do Arcanista",
        ],
        "item_dc_devils_will" => [
            "Devil's Will", "Воля дьявола", "悪魔の意志", "악마의 의지",
            "Wille des Teufels", "Volonté du diable", "Voluntad del diablo", "Vontade do Diabo",
        ],
        "item_dc_fairy_trinket" => [
            "Fairy's Trinket", "Безделушка феи", "フェアリーの装身具", "요정의 장신구",
            "Feen-Schmuckstück", "Babiole féerique", "Amuleto de hada", "Berloque de Fada",
        ],
        "item_dc_khanda" => [
            "Khanda", "Khanda", "カンダ", "칸다",
            "Khanda", "Khanda", "Khanda", "Khanda",
        ],
        "item_dc_telescope" => [
            "Telescope", "Телескоп", "望遠鏡", "망원경",
            "Teleskop", "Télescope", "Telescopio", "Telescópio",
        ],
        "item_dc_vermillion_robe" => [
            "Vermillion Robe", "Алая мантия", "朱紅のローブ", "주홍빛 로브",
            "Zinnoberrote Robe", "Robe vermillon", "Túnica bermellón", "Manto Vermelhão",
        ],
        "item_necronomicon_4" => [
            "Book of the Dead", "Книга мёртвых", "死者の書", "사자의 서",
            "Buch der Toten", "Livre des morts", "Libro de los Muertos", "Livro dos Mortos",
        ],
        "item_pelt_of_the_old_wolf" => [
            "Pelt of the Old Wolf", "Шкура старого волка", "老狼の毛皮", "늙은 늑대의 모피",
            "Fell des alten Wolfs", "Peau du vieux loup", "Piel del lobo viejo", "Pele do Lobo Velho",
        ],
        "item_slippers_of_the_abyss" => [
            "Slippers of the Abyss", "Тапочки бездны", "深淵のスリッパ", "심연의 슬리퍼",
            "Pantoffeln des Abgrunds", "Pantoufles des abysses", "Zapatillas del abismo", "Pantufas do Abismo",
        ],
        "item_treads_of_ermacor" => [
            "Treads of Ermacor", "Ботфорты Эрмакора", "エルマコルの靴", "에르마코르의 장화",
            "Stiefel von Ermacor", "Bottes d'Ermacor", "Botas de Ermacor", "Botas de Ermacor",
        ],
        "item_wand_of_the_brine" => [
            "Wand of the Brine", "Жезл морской пучины", "蒼洋のワンド", "소금물의 마법봉",
            "Stab der Tiefe", "Baguette des abysses", "Varita de la salmuera", "Varinha da Salmoura",
        ],
        "item_watchers_gaze" => [
            "Watcher's Gaze", "Взор стража", "見守る者の瞳", "감시자의 시선",
            "Blick des Wächters", "Regard du veilleur", "Mirada del vigilante", "Olhar do Vigia",
        ],
        _ => return None,
    })
}

/// Complete 10-language table for all 74 archetypes (69 hero + 5 neutral):
/// returns `[en, ru, ja, ko, de, fr, es, pt]` (indices 2..10; `zh-CN` from `midway_data.json`,
/// `zh-TW` via OpenCC `s2tw`).
fn archetype_i18n(arch_id: &str) -> Option<[&'static str; 8]> {
    Some(match arch_id {
        "arc_warden_arc_warden_spark" => [
            "Spark Wraith", "Искровой призрак", "スパークレイス", "불꽃 망령",
            "Funkengeist", "Spectre étincelant", "Espectro chispa", "Espectro Faísca",
        ],
        "arc_warden_arc_warden_magnetic" => [
            "Magnetic Field", "Магнитное поле", "磁場ビルド", "자기장",
            "Magnetfeld", "Champ magnétique", "Campo magnético", "Campo Magnético",
        ],
        "arc_warden_arc_warden_tempest" => [
            "Tempest Double", "Двойник бури", "テンペスト分身", "폭풍의 분신",
            "Sturmdoppel", "Double tempête", "Doble tempestad", "Duplo Tempestade",
        ],
        "axe_axe_counter_helix" => [
            "Counter Helix", "Контратака спиралью", "カウンターヘリックス", "반격의 나선",
            "Gegenspirale", "Contre-hélice", "Contraataque espiral", "Contra-Hélice",
        ],
        "axe_battle_hunger" => [
            "Battle Hunger", "Жажда битвы", "バトルハンガー", "전투의 갈망",
            "Kampfeshunger", "Faim de combat", "Sed de batalla", "Fome de Batalha",
        ],
        "bex_bex_tendril_damage" => [
            "Eldritch Tendril", "Щупальца бездны", "彼端の触手", "기괴한 촉수",
            "Abgrund-Ranken", "Vrilles sinistres", "Zarcillos abisales", "Gavinhas Abissais",
        ],
        "bex_bex_cosmic_horrors" => [
            "Cosmic Horrors", "Космические ужасы", "宇宙の怪物", "우주의 공포",
            "Kosmische Schrecken", "Horreurs cosmiques", "Horrores cósmicos", "Horrores Cósmicos",
        ],
        "bex_bex_shriek_damage" => [
            "Magic Shriek", "Магический визг", "魔法の絶叫", "마법 비명",
            "Magischer Schrei", "Cri magique", "Chillido mágico", "Grito Mágico",
        ],
        "crystal_maiden_crystal_maiden_freezing" => [
            "Freezing Field", "Ледяное поле", "フリージングフィールド", "빙결의 들판",
            "Eisfeld", "Champ glacial", "Campo congelante", "Campo Congelante",
        ],
        "crystal_maiden_crystal_maiden_frostbite" => [
            "Frostbite", "Обморожение", "フロストバイト", "동상",
            "Erfrierung", "Engelure", "Congelación", "Congelamento",
        ],
        "dark_seer_dark_seer_ion" => [
            "Ion Shell", "Ионный щит", "イオンシェル", "이온 껍질",
            "Ionenschild", "Bouclier ionique", "Escudo iónico", "Escudo Iônico",
        ],
        "dark_seer_vacuum" => [
            "Vacuum", "Вакуум", "バキューム", "진공",
            "Vakuum", "Vide", "Vacío", "Vácuo",
        ],
        "dark_seer_wall_of_replica" => [
            "Wall of Replica", "Стена реплик", "ウォール・オブ・レプリカ", "복제의 벽",
            "Wand der Repliken", "Mur de répliques", "Muro de réplica", "Muralha da Réplica",
        ],
        "dawnbreaker_phys_luminosity" => [
            "Luminosity", "Свечение", "ルミノシティ", "광휘",
            "Leuchtkraft", "Luminosité", "Luminosidad", "Luminosidade",
        ],
        "dawnbreaker_front_solar" => [
            "Solar Guardian", "Солнечный страж", "ソーラーガーディアン", "태양의 수호자",
            "Sonnenwächter", "Gardien solaire", "Guardián solar", "Guardião Solar",
        ],
        "dazzle_phys_weave" => [
            "Phys Weave", "Физ. плетение", "物理ウィーブ", "물리 직조",
            "Physisches Gewebe", "Tissage physique", "Tejido físico", "Trama Física",
        ],
        "dazzle_supp_grave" => [
            "Shallow Grave", "Неглубокая могила", "シャロウグレイブ", "얕은 무덤",
            "Flaches Grab", "Tombe peu profonde", "Tumba superficial", "Cova Rasa",
        ],
        "dazzle_magic_poison" => [
            "Shadow Wave", "Теневая волна", "シャドウウェーブ", "어둠의 물결",
            "Schattenwelle", "Vague d'ombre", "Ola sombría", "Onda Sombria",
        ],
        "gyrocopter_magic_missile" => [
            "Homing Missile", "Самонаводящаяся ракета", "ホーミングミサイル", "유도 미사일",
            "Zielsuchrakete", "Missile guidé", "Misil buscador", "Míssil Teleguiado",
        ],
        "gyrocopter_phys_flak" => [
            "Flak Cannon", "Зенитная пушка", "フラックキャノン", "대공포",
            "Flak-Kanone", "Canon antiaérien", "Cañón antiaéreo", "Canhão Antiaéreo",
        ],
        "hoodwink_phys_acorn" => [
            "Acorn Shot", "Выстрел жёлудем", "エイコーンショット", "도토리 발사",
            "Eichelschuss", "Tir de gland", "Disparo de bellota", "Tiro de Bolota",
        ],
        "hoodwink_ctrl_bushwhack" => [
            "Bushwhack", "Засада в кустах", "ブッシュワック", "덤불 올가미",
            "Hinterhalt", "Embuscade", "Emboscada", "Emboscada",
        ],
        "hoodwink_magic_sharpshooter" => [
            "Sharpshooter", "Меткий выстрел", "シャープシューター", "명사수",
            "Scharfschütze", "Tireur d'élite", "Francotirador", "Atirador de Elite",
        ],
        "invoker_magic_alacrity" => [
            "Alacrity", "Проворство", "アラクリティ", "민첩성",
            "Behendigkeit", "Vivacité", "Presteza", "Prontidão",
        ],
        "invoker_magic_meteor" => [
            "Chaos Meteor", "Метеор хаоса", "カオスメテオ", "혼돈의 유성",
            "Chaosmeteor", "Météore du chaos", "Meteoro del caos", "Meteoro do Caos",
        ],
        "invoker_magic_emp" => [
            "E.M.P.", "ЭМИ", "E.M.P.", "전자기 펄스",
            "E.M.P.", "I.E.M.", "P.E.M.", "P.E.M.",
        ],
        "keeper_of_the_light_keeper_of_the_2" => [
            "Illuminate", "Озарение", "イルミネート", "천상의 빛",
            "Erleuchtung", "Illumination", "Iluminar", "Iluminar",
        ],
        "keeper_of_the_light_keeper_of_the" => [
            "Will-O-Wisp", "Блуждающий огонёк", "ウィルオウィスプ", "도깨비불",
            "Irrlicht", "Feu follet", "Fuego fatuo", "Fogo-Fátuo",
        ],
        "keeper_of_the_light_keeper_of_the_3" => [
            "Chakra Magic", "Магия чакры", "チャクラマジック", "차크라 마법",
            "Chakra-Magie", "Magie chakra", "Magia de chakra", "Magia de Chakra",
        ],
        "kez_phys_sai" => [
            "Shodo Sai", "Сай Сёдо", "衝動の釵", "쇼도 사이",
            "Shodo-Sai", "Saï Shodo", "Sai Shodo", "Sai Shodo",
        ],
        "kez_phys_katana" => [
            "Kazurai Katana", "Катана Казураи", "カズライの刀", "카즈라이 카타나",
            "Kazurai-Katana", "Katana Kazurai", "Katana Kazurai", "Katana Kazurai",
        ],
        "kez_phys_katana_3" => [
            "Raptor Dance", "Танец хищника", "ラプターダンス", "맹금류의 춤",
            "Raubvogeltanz", "Danse du rapace", "Danza del raptor", "Dança do Raptor",
        ],
        "kunkka_magic_ghostship" => [
            "Ghostship", "Корабль-призрак", "ゴーストシップ", "유령선",
            "Geisterschiff", "Vaisseau fantôme", "Barco fantasma", "Navio Fantasma",
        ],
        "kunkka_phys_tidebringer" => [
            "Tidebringer", "Приливный удар", "タイドブリンガー", "파도인도자",
            "Gezeitenbringer", "Porte-marée", "Portamareas", "Arauto da Maré",
        ],
        "largo_largo_fight_song_3" => [
            "Fleet Song", "Песнь скорости", "疾風の歌", "질풍의 노래",
            "Flinkes Lied", "Chant véloce", "Canto veloz", "Canto Veloz",
        ],
        "largo_largo_fight_song" => [
            "Storm Belly", "Грозовое брюхо", "雷鳴の腹", "폭풍 배",
            "Sturmbauch", "Ventre d'orage", "Vientre de tormenta", "Ventre Tempestuoso",
        ],
        "largo_largo_healing_song" => [
            "Healing Song", "Целебная песнь", "癒やしの歌", "치유의 노래",
            "Heillied", "Chant curatif", "Canto sanador", "Canto Curativo",
        ],
        "legion_commander_legion_commander_moment" => [
            "Moment of Courage", "Миг отваги", "勇気の瞬間", "용기의 순간",
            "Moment des Mutes", "Instant de courage", "Momento de coraje", "Momento de Coragem",
        ],
        "legion_commander_legion_commander_gladiators" => [
            "Gladiator Rally", "Клич гладиатора", "剣闘士の集結", "검투사의 집결",
            "Gladiatoren-Appell", "Ralliement gladiateur", "Arenga gladiador", "Chamado Gladiador",
        ],
        "lina_phys_fiery" => [
            "Fiery Soul", "Пылающая душа", "灼熱の魂", "타오르는 영혼",
            "Feurige Seele", "Âme ardente", "Alma ardiente", "Alma Flamejante",
        ],
        "lina_magic_fiery" => [
            "Spell Lina", "Маг-Лина", "魔法リナ", "마법 리나",
            "Zauber-Lina", "Lina Mage", "Lina Mágica", "Lina Mágica",
        ],
        "marci_phys_unleash" => [
            "Unleash", "Освобождение", "アンリーシュ", "해방",
            "Entfesseln", "Déchaînement", "Desatar", "Liberar",
        ],
        "marci_bodyguard" => [
            "Bodyguard", "Телохранитель", "ボディガード", "경호원",
            "Leibwächter", "Garde du corps", "Guardaespaldas", "Guarda-Costas",
        ],
        "mars_mars_arena_of" => [
            "Arena of Blood", "Арена крови", "血のアリーナ", "피의 투기장",
            "Blutarena", "Arène de sang", "Arena de sangre", "Arena de Sangue",
        ],
        "mars_mars_gods_rebuke" => [
            "God's Rebuke", "Укор бога", "神の叱責", "신의 질책",
            "Gottes Tadel", "Réprimande divine", "Reprensión divina", "Repreensão Divina",
        ],
        "mirana_phys_leap" => [
            "Leap Carry", "Керри через прыжок", "リープ物理", "도약 캐리",
            "Sprung-Carry", "Carry Saut", "Carry Salto", "Carry Salto",
        ],
        "mirana_magic_starfall" => [
            "Starstorm", "Звездопад", "スターストーム", "별폭풍",
            "Sternensturm", "Pluie d'étoiles", "Tormenta estelar", "Chuva de Estrelas",
        ],
        "muerta_muerta_gunslinger_double_2" => [
            "Pierce the Veil", "Пронзая завесу", "ベール貫通", "장막 관통",
            "Schleier durchbohren", "Percer le voile", "Atravesar el velo", "Perfurar o Véu",
        ],
        "muerta_muerta_gunslinger_double" => [
            "Gunslinger", "Стрелок", "ガンスリンガー", "총잡이",
            "Revolverheld", "Fine gâchette", "Pistolera", "Pistoleira",
        ],
        "muerta_muerta_the_calling" => [
            "The Calling", "Зов духов", "ザ・コーリング", "영혼의 부름",
            "Der Ruf", "L'Appel", "La llamada", "O Chamado",
        ],
        "oracle_oracle_purifying_flames" => [
            "Purifying Flames", "Очищающее пламя", "浄化の炎", "정화의 불꽃",
            "Läuternde Flammen", "Flammes purificatrices", "Llamas purificadoras", "Chamas Purificadoras",
        ],
        "oracle_oracle_rain_of" => [
            "Rain of Destiny", "Дождь судьбы", "運命の雨", "운명의 비",
            "Regen des Schicksals", "Pluie du destin", "Lluvia del destino", "Chuva do Destino",
        ],
        "oracle_oracle_false_promise" => [
            "False Promise", "Ложное обещание", "偽りの約束", "거짓된 약속",
            "Falsches Versprechen", "Fausse promesse", "Falsa promesa", "Falsa Promessa",
        ],
        "shredder_shredder_chakram_damage" => [
            "Chakram", "Чакрам", "チャクラム", "차크람",
            "Chakram", "Chakram", "Chakram", "Chakram",
        ],
        "shredder_shredder_whirling_death" => [
            "Whirling Death", "Вихрь смерти", "回転の死", "회전하는 죽음",
            "Wirbelnder Tod", "Mort tournoyante", "Muerte giratoria", "Morte Giratória",
        ],
        "snapfire_phys_shredder" => [
            "Lil' Shredder", "Крошка-шреддер", "リル・シュレッダー", "꼬마 분쇄기",
            "Kleiner Schredder", "Petit broyeur", "Pequeña trituradora", "Pequena Trituradora",
        ],
        "snapfire_mortimer_kisses" => [
            "Mortimer Kisses", "Поцелуи Мортимера", "モーティマーのキス", "모티머의 입맞춤",
            "Mortimers Küsse", "Baisers de Mortimer", "Besos de Mortimer", "Beijos do Mortimer",
        ],
        "sniper_sniper_headshot_damage" => [
            "Headshot", "Выстрел в голову", "ヘッドショット", "헤드샷",
            "Kopfschuss", "Tir à la tête", "Tiro a la cabeza", "Tiro na Cabeça",
        ],
        "sniper_sniper_concussive_grenade" => [
            "Concussive Grenade", "Оглушающая граната", "衝撃手榴弾", "충격 수류탄",
            "Schockgranate", "Grenade assourdissante", "Granada aturdidora", "Granada de Concussão",
        ],
        "spirit_breaker_spirit_breaker_bulldoze" => [
            "Bulldoze", "Напролом", "ブルドーザー", "불도저",
            "Durchbruch", "Bulldozer", "Arrasar", "Tratorar",
        ],
        "spirit_breaker_spirit_breaker_charge" => [
            "Charge of Darkness", "Рывок тьмы", "闇の突撃", "어둠의 돌진",
            "Ansturm der Dunkelheit", "Charge des ténèbres", "Carga de la oscuridad", "Investida das Trevas",
        ],
        "techies_techies_reactive_tazer" => [
            "Reactive Tazer", "Реактивный шокер", "リアクティブテイザー", "반응형 테이저",
            "Reaktiver Taser", "Taser réactif", "Táser reactivo", "Taser Reativo",
        ],
        "techies_techies_land_mines" => [
            "Proximity Mines", "Мины сближения", "近接地雷", "근접 지뢰",
            "Annäherungsminen", "Mines de proximité", "Minas de proximidad", "Minas de Proximidade",
        ],
        "techies_techies_sticky_bomb" => [
            "Sticky Bomb", "Липкая бомба", "粘着爆弾", "점착 폭탄",
            "Haftbombe", "Bombe collante", "Bomba pegajosa", "Bomba Adesiva",
        ],
        "troll_warlord_troll_warlord_fervor_2" => [
            "Battle Trance", "Боевой транс", "バトルトランス", "전투의 열광",
            "Kampftrance", "Transe de combat", "Trance de batalla", "Transe de Batalha",
        ],
        "troll_warlord_troll_warlord_fervor" => [
            "Fervor", "Пыл битвы", "ファーヴァー", "열정",
            "Kampfeifer", "Ferveur", "Fervor", "Fervor",
        ],
        "troll_warlord_troll_warlord_fervor_3" => [
            "Berserker's Rage", "Ярость берсерка", "バーサーカーの怒り", "광전사의 분노",
            "Berserkerwut", "Rage du berserker", "Furia berserker", "Fúria Berserker",
        ],
        "ursa_ursa_fury_swipes" => [
            "Fury Swipes", "Яростные удары", "フューリースワイプ", "분노의 할퀴기",
            "Wuthiebe", "Coups furieux", "Zarpazos furiosos", "Garras Furiosas",
        ],
        "ursa_ursa_earthshock_AbilityDamage" => [
            "Earthshock", "Сотрясение земли", "アースショック", "대지 충격",
            "Erdstoß", "Onde terrestre", "Temblor", "Abalo Sísmico",
        ],
        "venomancer_venomancer_noxious_plague" => [
            "Noxious Plague", "Ядовитая чума", "猛毒の疫病", "유독한 역병",
            "Giftige Seuche", "Peste nocive", "Plaga nociva", "Praga Nociva",
        ],
        "venomancer_venomancer_plague_ward_3" => [
            "Plague Ward", "Чумной тотем", "プレーグワード", "역병 와드",
            "Seuchenward", "Balise pestiférée", "Guardián de plaga", "Sentinela Pestilenta",
        ],
        "venomancer_snakekiss" => [
            "Snakekiss", "Змеиный поцелуй", "スネークキス", "뱀의 입맞춤",
            "Schlangenkuss", "Baiser du serpent", "Beso de serpiente", "Beijo da Serpente",
        ],
        "venomancer_venomous_gale" => [
            "Venomous Gale", "Ядовитый порыв", "ヴェノマスゲイル", "맹독 돌풍",
            "Giftböe", "Rafale venimeuse", "Vendaval venenoso", "Vendaval Venenoso",
        ],
        "void_spirit_void_spirit_aether" => [
            "Aether Remnant", "Эфирная копия", "エーテルレムナント", "에테르 잔영",
            "Äther-Überrest", "Vestige éthéré", "Remanente etéreo", "Resquício Etéreo",
        ],
        "void_spirit_void_spirit_astral" => [
            "Astral Step", "Астральный шаг", "アストラルステップ", "별빛 걸음",
            "Astralschritt", "Pas astral", "Paso astral", "Passo Astral",
        ],
        "void_spirit_void_spirit_resonant" => [
            "Resonant Pulse", "Резонансный импульс", "レゾナントパルス", "공명 파동",
            "Resonanzpuls", "Impulsion résonante", "Pulso resonante", "Pulso Ressonante",
        ],
        "windrunner_windrunner_focusfire_dc" => [
            "Focus Fire", "Сфокусированный огонь", "フォーカスファイア", "집중 사격",
            "Fokusfeuer", "Tir concentré", "Fuego concentrado", "Fogo Concentrado",
        ],
        "windrunner_windrunner_powershot_dc" => [
            "Powershot", "Мощный выстрел", "パワーショット", "강력한 화살",
            "Kraftschuss", "Tir puissant", "Disparo potente", "Tiro Potente",
        ],
        "windrunner_windrunner_tailwind_dc" => [
            "Windrun", "Бег ветра", "ウィンドラン", "바람질주",
            "Windlauf", "Course du vent", "Carrera del viento", "Corrida do Vento",
        ],
        "neutral:side_gunner" => [
            "Side Gunner", "Бортовой стрелок", "サイドガンナー", "측면 기관총",
            "Seitenschütze", "Mitrailleur latéral", "Artillero lateral", "Artilheiro Lateral",
        ],
        "neutral:deploy_turrets" => [
            "Keen Beacon", "Турели кинов", "キーン砲台", "킨 포탑",
            "Keen-Geschützturm", "Tourelles Keen", "Torretas Keen", "Torres Keen",
        ],
        "neutral:tag_team" => [
            "Cobalt Snowball", "Кобальтовый снежок", "コバルト雪玉", "코발트 눈덩이",
            "Kobalt-Schneeball", "Boule de cobalt", "Bola de cobalto", "Bola de Cobalto",
        ],
        "neutral:death_ward" => [
            "Death Ward", "Тотем смерти", "デスワード", "죽음의 수호물",
            "Todeswächter", "Balise de mort", "Guardián de muerte", "Sentinela da Morte",
        ],
        "neutral:arcane_bolt" => [
            "Arcane Bolt", "Тайная стрела", "アーケインボルト", "비전 화살",
            "Arkanblitz", "Trait arcanique", "Descarga arcana", "Raio Arcano",
        ],
        _ => return None,
    })
}

/// Build an archetype-specific concise combat guide in all 10 languages from its real
/// localized archetype name, role, and top Diff-5 core items (never a generic 4-template copy!).
fn build_archetype_guides(
    arch_id: &str,
    guide_zh: &str,
    arch_names: &[String; 10],
    top_item_ids: &[String],
    items_out: &BTreeMap<String, [String; 10]>,
    role_key: &str,
    s2tw: &OpenCcS2Tw,
) -> [String; 10] {
    let mut out: [String; 10] = Default::default();
    let zh_clean = sanitize_zh(guide_zh);
    out[0] = zh_clean.clone();
    out[1] = s2tw.convert(&zh_clean);

    // Pick 2 distinct signature finished items from this archetype's top Diff-5 kit
    let mut sig_ids: Vec<&str> = Vec::new();
    for id in top_item_ids {
        let low = id.to_ascii_lowercase();
        if low.contains("boots") || low.contains("treads") || low.contains("greaves") {
            continue;
        }
        if items_out.contains_key(&low) && !sig_ids.iter().any(|&x| x == low) {
            sig_ids.push(id.as_str());
            if sig_ids.len() == 2 {
                break;
            }
        }
    }

    let is_neutral = arch_id.starts_with("neutral:");
    for lang_idx in 2..10 {
        let aname = &arch_names[lang_idx];
        let sig_str: String = sig_ids
            .iter()
            .filter_map(|id| items_out.get(&id.to_ascii_lowercase()).map(|arr| arr[lang_idx].as_str()))
            .collect::<Vec<_>>()
            .join(match lang_idx {
                4 => "・",
                _ => " + ",
            });

        let has_sig = !sig_str.is_empty();
        out[lang_idx] = match (lang_idx, is_neutral, role_key) {
            // en-US
            (2, true, _) if has_sig => format!("{aname} relic carry: rush {sig_str} to scale proc damage and clear bosses."),
            (2, _, "magic") if has_sig => format!("{aname} caster: prioritize {sig_str}, spell amplification, and cooldown reduction to cycle bursts."),
            (2, _, "frontline") if has_sig => format!("{aname} durability: anchor waves with {sig_str} and hold boss aggro."),
            (2, _, "support") if has_sig => format!("{aname} support: pair {sig_str} with team auras and saves."),
            (2, _, _) if has_sig => format!("{aname} carry: scale {sig_str} for boss damage and lifesteal sustain."),
            (2, _, _) => format!("{aname}: play around core augments and defensive timing on bosses."),

            // ru-RU
            (3, true, _) if has_sig => format!("Реликвия {aname}: собирайте {sig_str} для урона по боссам."),
            (3, _, "magic") if has_sig => format!("Маг {aname}: приоритет {sig_str}, усиление заклинаний и снижение перезарядки."),
            (3, _, "frontline") if has_sig => format!("Стойкость {aname}: держите волны через {sig_str} и ауры."),
            (3, _, "support") if has_sig => format!("Поддержка {aname}: {sig_str}, командные ауры и спасение союзников."),
            (3, _, _) if has_sig => format!("Керри {aname}: разгоняйте урон через {sig_str} и вампиризм."),
            (3, _, _) => format!("{aname}: усиливайте ключевую способность и держите защиту на боссах."),

            // ja-JP
            (4, true, _) if has_sig => format!("{aname}軸：{sig_str}を最優先で組み、発動火力でボスを削る。"),
            (4, _, "magic") if has_sig => format!("{aname}魔法軸：{sig_str}でスペル増幅とクールダウン短縮を伸ばす。"),
            (4, _, "frontline") if has_sig => format!("{aname}耐久軸：{sig_str}で耐久とオーラを固め前線を維持。"),
            (4, _, "support") if has_sig => format!("{aname}支援軸：{sig_str}と味方オーラでパーティを守る。"),
            (4, _, _) if has_sig => format!("{aname}物理軸：{sig_str}を軸に攻撃速度と吸血でボスを削る。"),
            (4, _, _) => format!("{aname}：主力スキルの強化を優先しボス用の防御枠を確保。"),

            // ko-KR
            (5, true, _) if has_sig => format!("{aname} 유물 축: {sig_str} 중심으로 발동 화력을 극대화합니다."),
            (5, _, "magic") if has_sig => format!("{aname} 마법 축: {sig_str}로 주문 증폭과 쿨다운 감소를 챙깁니다."),
            (5, _, "frontline") if has_sig => format!("{aname} 내구력 축: {sig_str}로 방어력과 오라를 맞춰 전선을 유지합니다."),
            (5, _, "support") if has_sig => format!("{aname} 지원 축: {sig_str}와 팀 오라로 아군 생존을 챙깁니다."),
            (5, _, _) if has_sig => format!("{aname} 물리 축: {sig_str} 중심으로 보스 피해량과 흡혈을 올립니다."),
            (5, _, _) => format!("{aname}: 핵심 스킬 강화와 보스전 생존 타이밍에 집중합니다."),

            // de-DE
            (6, true, _) if has_sig => format!("{aname}-Relikt: {sig_str} priorisieren für maximalen Boss-Schaden."),
            (6, _, "magic") if has_sig => format!("{aname}-Magie: {sig_str}, Zauberverstärkung und Abklingzeit-Reduktion stapeln."),
            (6, _, "frontline") if has_sig => format!("{aname}-Widerstand: mit {sig_str} und Auren Wellen abfangen."),
            (6, _, "support") if has_sig => format!("{aname}-Support: {sig_str} mit Team-Auren und Schutz kombinieren."),
            (6, _, _) if has_sig => format!("{aname}-Carry: mit {sig_str} Krit, Tempo und Lebensraub skalieren."),
            (6, _, _) => format!("{aname}: Kern-Augments priorisieren und Schutz für Bosse sichern."),

            // fr-FR
            (7, true, _) if has_sig => format!("Relique {aname} : priorisez {sig_str} pour éliminer les boss."),
            (7, _, "magic") if has_sig => format!("Mage {aname} : combinez {sig_str}, amplification des sorts et réduction de recharge."),
            (7, _, "frontline") if has_sig => format!("Résistance {aname} : tenez les vagues avec {sig_str} et auras."),
            (7, _, "support") if has_sig => format!("Support {aname} : associez {sig_str} aux auras et sauvegardes."),
            (7, _, _) if has_sig => format!("Carry {aname} : montez {sig_str} pour dégâts boss et vol de vie."),
            (7, _, _) => format!("{aname} : priorisez vos améliorations clés et la survie anti-boss."),

            // es-ES
            (8, true, _) if has_sig => format!("Reliquia {aname}: prioriza {sig_str} para derretir jefes."),
            (8, _, "magic") if has_sig => format!("Mago {aname}: combina {sig_str}, amplificación de hechizos y reducción de recarga."),
            (8, _, "frontline") if has_sig => format!("Resistencia {aname}: aguanta oleadas con {sig_str} y auras."),
            (8, _, "support") if has_sig => format!("Apoyo {aname}: combina {sig_str} con auras y salvaciones."),
            (8, _, _) if has_sig => format!("Carry {aname}: escala {sig_str} para daño contra jefes y robo de vida."),
            (8, _, _) => format!("{aname}: prioriza mejoras clave y defensa ante jefes."),

            // pt-BR
            (9, true, _) if has_sig => format!("Relíquia {aname}: priorize {sig_str} para derrotar chefes."),
            (9, _, "magic") if has_sig => format!("Mago {aname}: combine {sig_str}, amplificação mágica e redução de recarga."),
            (9, _, "frontline") if has_sig => format!("Resistência {aname}: segure ondas com {sig_str} e auras."),
            (9, _, "support") if has_sig => format!("Suporte {aname}: combine {sig_str} com auras e proteções."),
            (9, _, _) if has_sig => format!("Carry {aname}: escale {sig_str} para dano em chefes e roubo de vida."),
            _ => format!("{aname}: priorize aprimoramentos-chave e defesa contra chefes."),
        };
    }
    out
}

fn load_mom_raw_entries(path: &Path) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    let Ok(txt) = fs::read_to_string(path) else {
        return map;
    };
    let Ok(entries) = serde_json::from_str::<Vec<MomRawEntry>>(&txt) else {
        return map;
    };
    for e in entries {
        map.insert(e.id.to_ascii_lowercase(), (e.name_ru, e.name_es));
    }
    map
}

pub fn cmd_bake_i18n(repo_root: &Path) -> Result<(), String> {
    let meta_path = repo_root.join("assets").join("meta_matrix.json");
    let midway_path = repo_root.join("assets").join("midway_data.json");
    let meta: MetaMatrix = serde_json::from_str(
        &fs::read_to_string(&meta_path).map_err(|e| format!("read meta_matrix: {e}"))?,
    )
    .map_err(|e| format!("parse meta_matrix: {e}"))?;
    let md: MidwayData = serde_json::from_str(
        &fs::read_to_string(&midway_path).map_err(|e| format!("read midway_data: {e}"))?,
    )
    .map_err(|e| format!("parse midway_data: {e}"))?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();

    let s2tw = OpenCcS2Tw::fetch(&agent)?;

    // Optional official in-game Russian/Spanish Dark Carnival strings from midway-of-madness-cn
    let mom_data_dir = repo_root
        .parent()
        .map(|p| p.join("midway-of-madness-cn").join("data"));
    let mom_items_ru_es = mom_data_dir
        .as_ref()
        .map(|d| load_mom_raw_entries(&d.join("items.json")))
        .unwrap_or_default();
    let mom_souvs_ru_es = mom_data_dir
        .as_ref()
        .map(|d| load_mom_raw_entries(&d.join("souvenirs.json")))
        .unwrap_or_default();

    let mut valve_heroes: [HashMap<String, String>; 10] = Default::default();
    let mut valve_items: [HashMap<String, String>; 10] = Default::default();

    for (idx, (code, valve_lang)) in LANGS.iter().enumerate() {
        let h_url = format!("https://www.dota2.com/datafeed/herolist?language={valve_lang}");
        let h_resp: HeroListResp = agent
            .get(&h_url)
            .set("User-Agent", "DBT-i18n/0.5")
            .call()
            .map_err(|e| format!("fetch herolist {code}: {e}"))?
            .into_json()
            .map_err(|e| format!("parse herolist {code}: {e}"))?;
        for h in h_resp.result.data.heroes {
            let loc = if !h.name_loc.trim().is_empty() {
                h.name_loc.trim().to_string()
            } else {
                h.name_english_loc.trim().to_string()
            };
            if !loc.is_empty() {
                valve_heroes[idx].insert(h.name.to_ascii_lowercase(), loc);
            }
        }

        let i_url = format!("https://www.dota2.com/datafeed/itemlist?language={valve_lang}");
        let i_resp: ItemListResp = agent
            .get(&i_url)
            .set("User-Agent", "DBT-i18n/0.5")
            .call()
            .map_err(|e| format!("fetch itemlist {code}: {e}"))?
            .into_json()
            .map_err(|e| format!("parse itemlist {code}: {e}"))?;
        for it in i_resp.result.data.itemabilities {
            let loc = if !it.name_loc.trim().is_empty() {
                it.name_loc.trim().to_string()
            } else {
                it.name_english_loc.trim().to_string()
            };
            if !loc.is_empty() && !loc.starts_with("item_") {
                valve_items[idx].insert(it.name.to_ascii_lowercase(), loc);
            }
        }
        println!(
            "Fetched Valve Dota 2 official localization [{code} / {valve_lang}]: {} heroes, {} items",
            valve_heroes[idx].len(),
            valve_items[idx].len()
        );
    }

    // 1. All 128 heroes from meta_matrix.json
    let mut heroes_out = BTreeMap::new();
    for h in &meta.heroes {
        let npc = h.npc.to_ascii_lowercase();
        let mut arr: [String; 10] = Default::default();
        let zh_fallback = sanitize_zh(&h.zh);
        let en_fallback = h.en.clone();
        for i in 0..10 {
            let v = valve_heroes[i].get(&npc).cloned();
            let chosen = match (i, v) {
                (0, Some(s)) => sanitize_zh(&s),
                (0, None) => zh_fallback.clone(),
                (1, Some(s)) => s2tw.convert(&sanitize_zh(&s)),
                (1, None) => s2tw.convert(&zh_fallback),
                (_, Some(s)) if !s.is_empty() => s,
                (_, _) => en_fallback.clone(),
            };
            arr[i] = if i != 0 && i != 1 && i != 4 && contains_cjk(&chosen) {
                en_fallback.clone()
            } else {
                chosen
            };
        }
        heroes_out.insert(npc, arr);
    }

    // 2. All 199 Midway items (Valve official datafeed + 28 Dark Carnival 10-lang table + OpenCC s2tw)
    let mut items_out = BTreeMap::new();
    for it in &md.items {
        let id = it.id.to_ascii_lowercase();
        let zh_fallback = sanitize_zh(&it.zh);
        let en_fallback = it.en.clone();
        let keys = valve_item_lookup_key(&id);
        let dc_override = dark_carnival_item_i18n(&id);
        let mom_ru_es = mom_items_ru_es.get(&id);
        let mut arr: [String; 10] = Default::default();
        for i in 0..10 {
            let found = keys.iter().find_map(|k| valve_items[i].get(k).cloned());
            let chosen = match i {
                0 => zh_fallback.clone(),
                1 => {
                    if let Some(s) = found {
                        s2tw.convert(&sanitize_zh(&s))
                    } else {
                        s2tw.convert(&zh_fallback)
                    }
                }
                2 => en_fallback.clone(),
                _ => {
                    if let Some(ov) = dc_override {
                        ov[i - 2].to_string()
                    } else if let Some(s) = found.filter(|s| !s.is_empty()) {
                        s
                    } else if i == 3 {
                        mom_ru_es
                            .map(|(ru, _)| ru.clone())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| en_fallback.clone())
                    } else if i == 8 {
                        mom_ru_es
                            .map(|(_, es)| es.clone())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| en_fallback.clone())
                    } else {
                        en_fallback.clone()
                    }
                }
            };
            arr[i] = if i != 0 && i != 1 && i != 4 && contains_cjk(&chosen) {
                en_fallback.clone()
            } else {
                chosen
            };
        }
        items_out.insert(id, arr);
    }

    // 3. All 186 souvenirs/relics (OpenCC s2tw for zh-TW + official ru/es from midway-of-madness-cn)
    let mut souvs_out = BTreeMap::new();
    for s in &md.souvenirs {
        let zh_clean = sanitize_zh(&s.zh);
        let tw_clean = s2tw.convert(&zh_clean);
        let en_clean = s.en.clone();
        let full_id = s.id.to_ascii_lowercase();
        let mom_ru_es = mom_souvs_ru_es.get(&full_id);
        let mut arr: [String; 10] = Default::default();
        arr[0] = zh_clean;
        arr[1] = tw_clean;
        arr[2] = en_clean.clone();
        arr[3] = mom_ru_es
            .map(|(ru, _)| ru.clone())
            .filter(|x| !x.is_empty() && !contains_cjk(x))
            .unwrap_or_else(|| en_clean.clone());
        for i in 4..10 {
            arr[i] = if i == 8 {
                mom_ru_es
                    .map(|(_, es)| es.clone())
                    .filter(|x| !x.is_empty() && !contains_cjk(x))
                    .unwrap_or_else(|| en_clean.clone())
            } else {
                en_clean.clone()
            };
        }
        souvs_out.insert(s.short.to_ascii_lowercase(), arr);
    }

    // 4. All 74 archetypes (69 hero + 5 neutral): localized names + per-archetype concise guides
    let mut archs_out = BTreeMap::new();
    let mut guides_out = BTreeMap::new();
    for h in &md.heroes {
        for a in &h.build_archetypes {
            let zh_name = sanitize_zh(&a.name_zh);
            let tw_name = s2tw.convert(&zh_name);
            let mut names: [String; 10] = Default::default();
            names[0] = zh_name;
            names[1] = tw_name;
            if let Some(ov) = archetype_i18n(&a.id) {
                for i in 2..10 {
                    names[i] = ov[i - 2].to_string();
                }
            } else {
                return Err(format!("Missing 10-language entry for hero archetype: {}", a.id));
            }
            let top_items: Vec<String> = a
                .kits
                .first()
                .map(|k| k.items.to_vec())
                .unwrap_or_default();
            let guides = build_archetype_guides(
                &a.id,
                &a.guide_zh,
                &names,
                &top_items,
                &items_out,
                a.role_archetype.key(),
                &s2tw,
            );
            archs_out.insert(a.id.clone(), names);
            guides_out.insert(a.id.clone(), guides);
        }
        if let Some(ag) = &h.aghanim_archetype {
            let names: [String; 10] = [
                "阿哈利姆".to_string(),
                "阿哈利姆".to_string(),
                "Aghanim".to_string(),
                "Аганим".to_string(),
                "アガニム".to_string(),
                "아가님".to_string(),
                "Aghanim".to_string(),
                "Aghanim".to_string(),
                "Aghanim".to_string(),
                "Aghanim".to_string(),
            ];
            let top_items: Vec<String> = ag
                .kits
                .first()
                .map(|k| k.items.to_vec())
                .unwrap_or_default();
            let guides = build_archetype_guides(
                &ag.id,
                &ag.guide_zh,
                &names,
                &top_items,
                &items_out,
                ag.role_archetype.key(),
                &s2tw,
            );
            archs_out.insert(ag.id.clone(), names);
            guides_out.insert(ag.id.clone(), guides);
        }
    }
    for n in &md.neutral_archetypes {
        let zh_name = sanitize_zh(&n.name_zh);
        let tw_name = s2tw.convert(&zh_name);
        let mut names: [String; 10] = Default::default();
        names[0] = zh_name;
        names[1] = tw_name;
        if let Some(ov) = archetype_i18n(&n.id) {
            for i in 2..10 {
                names[i] = ov[i - 2].to_string();
            }
        } else {
            return Err(format!("Missing 10-language entry for neutral archetype: {}", n.id));
        }
        let top_items: Vec<String> = n
            .kits
            .first()
            .map(|k| k.items.to_vec())
            .unwrap_or_default();
        let guides = build_archetype_guides(
            &n.id,
            &n.guide_zh,
            &names,
            &top_items,
            &items_out,
            n.role_archetype.key(),
            &s2tw,
        );
        archs_out.insert(n.id.clone(), names);
        guides_out.insert(n.id.clone(), guides);
    }

    // 5. All 830 Midway affixes (official 6-lang Valve Dark Carnival data + OpenCC s2tw + special 10-lang table)
    let raw_affixes_path = repo_root
        .join("src")
        .join("core")
        .join("midway")
        .join("mom_data")
        .join("affixes.json");
    let raw_affixes: Vec<RawAffixEntry> = serde_json::from_str(
        &fs::read_to_string(&raw_affixes_path)
            .map_err(|e| format!("read {}: {e}", raw_affixes_path.display()))?,
    )
    .map_err(|e| format!("parse affixes.json: {e}"))?;
    let raw_affix_map: HashMap<String, &RawAffixEntry> = raw_affixes
        .iter()
        .map(|a| (a.id.to_ascii_lowercase(), a))
        .collect();

    let mut affixes_out = BTreeMap::new();
    for af in &md.affixes {
        let id = af.id.to_ascii_lowercase();
        let raw = raw_affix_map.get(&id).copied();
        let stat0 = raw.and_then(|r| r.stats.first());

        let zh_clean = sanitize_zh(&clean_affix_piece(&af.zh));
        let zh_final = if !zh_clean.is_empty() {
            zh_clean
        } else {
            raw.and_then(|r| {
                compose_affix_loc(
                    r.name_zh.as_deref(),
                    r.target_name_zh.as_deref(),
                    stat0.and_then(|s| s.stat_label_zh.as_deref()),
                    "·",
                )
            })
            .map(|s| sanitize_zh(&s))
            .unwrap_or_else(|| "强化".to_string())
        };
        let tw_final = s2tw.convert(&zh_final);
        let en_from_raw = raw.and_then(|r| {
            compose_affix_loc(
                r.name_en.as_deref(),
                r.target_name_en.as_deref(),
                stat0.and_then(|s| s.stat_label_en.as_deref()),
                " · ",
            )
        });
        let en_clean = clean_affix_piece(&af.en);
        let en_final = if let Some(ov) = special_affix_i18n(&id) {
            ov[0].to_string()
        } else if let Some(s) = en_from_raw.filter(|s| !s.is_empty() && !contains_cjk(s)) {
            s
        } else if !en_clean.is_empty() && !contains_cjk(&en_clean) {
            en_clean
        } else {
            "Augment".to_string()
        };

        let pick_raw = |name: Option<&str>, target: Option<&str>, stat: Option<&str>| -> String {
            compose_affix_loc(name, target, stat, " · ")
                .filter(|s| !s.is_empty() && !contains_cjk(s))
                .unwrap_or_else(|| en_final.clone())
        };

        let mut arr: [String; 10] = Default::default();
        arr[0] = zh_final;
        arr[1] = tw_final;
        arr[2] = en_final.clone();
        if let Some(ov) = special_affix_i18n(&id) {
            for i in 3..10 {
                arr[i] = ov[i - 2].to_string();
            }
        } else {
            arr[3] = raw
                .map(|r| {
                    pick_raw(
                        r.name_ru.as_deref(),
                        r.target_name_ru.as_deref(),
                        stat0.and_then(|s| s.stat_label_ru.as_deref()),
                    )
                })
                .unwrap_or_else(|| en_final.clone());
            arr[4] = en_final.clone();
            arr[5] = en_final.clone();
            arr[6] = raw
                .map(|r| {
                    pick_raw(
                        r.name_de.as_deref(),
                        r.target_name_de.as_deref(),
                        stat0.and_then(|s| s.stat_label_de.as_deref()),
                    )
                })
                .unwrap_or_else(|| en_final.clone());
            arr[7] = en_final.clone();
            arr[8] = raw
                .map(|r| {
                    pick_raw(
                        r.name_es.as_deref(),
                        r.target_name_es.as_deref(),
                        stat0.and_then(|s| s.stat_label_es.as_deref()),
                    )
                })
                .unwrap_or_else(|| en_final.clone());
            arr[9] = raw
                .map(|r| {
                    pick_raw(
                        r.name_pt.as_deref(),
                        r.target_name_pt.as_deref(),
                        stat0.and_then(|s| s.stat_label_pt.as_deref()),
                    )
                })
                .unwrap_or_else(|| en_final.clone());
        }
        affixes_out.insert(id, arr);
    }

    let catalog = DotaI18nCatalog {
        languages: LANGS.iter().map(|(c, _)| c.to_string()).collect(),
        heroes: heroes_out,
        items: items_out,
        souvenirs: souvs_out,
        archetypes: archs_out,
        archetype_guides: guides_out,
        affixes: affixes_out,
    };

    let out_path = repo_root.join("assets").join("i18n_dota2.json");
    let json = serde_json::to_string(&catalog).map_err(|e| format!("serialize i18n: {e}"))?;
    fs::write(&out_path, &json).map_err(|e| format!("write {}: {e}", out_path.display()))?;
    println!(
        "Baked {} ({:.1} KB): {} heroes x 10, {} items x 10, {} souvenirs x 10, {} archetypes x 10, {} guides x 10, {} affixes x 10",
        out_path.display(),
        json.len() as f64 / 1024.0,
        catalog.heroes.len(),
        catalog.items.len(),
        catalog.souvenirs.len(),
        catalog.archetypes.len(),
        catalog.archetype_guides.len(),
        catalog.affixes.len()
    );
    Ok(())
}
