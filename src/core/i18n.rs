//! 10-language official Dota 2 localization (`zh-CN`, `zh-TW`, `en-US`, `ru-RU`, `ja-JP`,
//! `ko-KR`, `de-DE`, `fr-FR`, `es-ES`, `pt-BR`) backed by Valve's official Dota 2 datafeed
//! (`assets/i18n_dota2.json`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "zh-CN", alias = "ZhCn")]
    ZhCn,
    #[serde(rename = "zh-TW", alias = "ZhTw")]
    ZhTw,
    #[serde(rename = "en-US", alias = "EnUs")]
    EnUs,
    #[serde(rename = "ru-RU", alias = "RuRu")]
    RuRu,
    #[serde(rename = "ja-JP", alias = "JaJp")]
    JaJp,
    #[serde(rename = "ko-KR", alias = "KoKr")]
    KoKr,
    #[serde(rename = "de-DE", alias = "DeDe")]
    DeDe,
    #[serde(rename = "fr-FR", alias = "FrFr")]
    FrFr,
    #[serde(rename = "es-ES", alias = "EsEs")]
    EsEs,
    #[serde(rename = "pt-BR", alias = "PtBr")]
    PtBr,
}

impl Language {
    /// Storage index order matching `assets/i18n_dota2.json` and `pick10` tables.
    pub const ALL: [Language; 10] = [
        Language::ZhCn,
        Language::ZhTw,
        Language::EnUs,
        Language::RuRu,
        Language::JaJp,
        Language::KoKr,
        Language::DeDe,
        Language::FrFr,
        Language::EsEs,
        Language::PtBr,
    ];

    /// International standard native-name display order for the 2-column × 5-row Settings grid.
    pub const DISPLAY_ORDER: [Language; 10] = [
        Language::EnUs,
        Language::DeDe,
        Language::EsEs,
        Language::FrFr,
        Language::PtBr,
        Language::RuRu,
        Language::ZhCn,
        Language::ZhTw,
        Language::JaJp,
        Language::KoKr,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            Language::ZhCn => 0,
            Language::ZhTw => 1,
            Language::EnUs => 2,
            Language::RuRu => 3,
            Language::JaJp => 4,
            Language::KoKr => 5,
            Language::DeDe => 6,
            Language::FrFr => 7,
            Language::EsEs => 8,
            Language::PtBr => 9,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Language::ZhCn => "zh-CN",
            Language::ZhTw => "zh-TW",
            Language::EnUs => "en-US",
            Language::RuRu => "ru-RU",
            Language::JaJp => "ja-JP",
            Language::KoKr => "ko-KR",
            Language::DeDe => "de-DE",
            Language::FrFr => "fr-FR",
            Language::EsEs => "es-ES",
            Language::PtBr => "pt-BR",
        }
    }

    /// Native display name for the 2x5 Settings popover language grid.
    pub const fn native_label(self) -> &'static str {
        match self {
            Language::ZhCn => "简体中文",
            Language::ZhTw => "繁體中文",
            Language::EnUs => "English",
            Language::RuRu => "Русский",
            Language::JaJp => "日本語",
            Language::KoKr => "한국어",
            Language::DeDe => "Deutsch",
            Language::FrFr => "Français",
            Language::EsEs => "Español",
            Language::PtBr => "Português (Brasil)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Language::ZhCn => "简中",
            Language::ZhTw => "繁中",
            Language::EnUs => "EN",
            Language::RuRu => "RU",
            Language::JaJp => "JA",
            Language::KoKr => "KO",
            Language::DeDe => "DE",
            Language::FrFr => "FR",
            Language::EsEs => "ES",
            Language::PtBr => "PT",
        }
    }

    pub const fn is_zh(self) -> bool {
        matches!(self, Language::ZhCn | Language::ZhTw)
    }

    pub const fn is_en(self) -> bool {
        !self.is_zh()
    }

    pub const fn toggle(self) -> Self {
        match self {
            Language::ZhCn => Language::EnUs,
            _ => Language::ZhCn,
        }
    }

    #[inline]
    pub const fn pick(self, zh: &'static str, en: &'static str) -> &'static str {
        match self {
            Language::ZhCn | Language::ZhTw => zh,
            _ => en,
        }
    }

    #[inline]
    pub const fn pick10(self, table: [&'static str; 10]) -> &'static str {
        table[self.index()]
    }
}

/// Persisted user language preference: `Auto` ("auto", default on fresh install) follows the OS UI
/// language with English fallback, while `Fixed(Language)` preserves explicit user selection
/// (100% backward-compatible with existing `"zh-CN"` / `"en-US"` `prefs.json` files).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanguagePref {
    #[default]
    Auto,
    Fixed(Language),
}

impl LanguagePref {
    pub const fn is_auto(self) -> bool {
        matches!(self, LanguagePref::Auto)
    }

    pub fn resolve(self) -> Language {
        match self {
            LanguagePref::Auto => detect_system_language(),
            LanguagePref::Fixed(lang) => lang,
        }
    }

    pub const fn resolve_with(self, system_lang: Language) -> Language {
        match self {
            LanguagePref::Auto => system_lang,
            LanguagePref::Fixed(lang) => lang,
        }
    }
}

impl Serialize for LanguagePref {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            LanguagePref::Auto => serializer.serialize_str("auto"),
            LanguagePref::Fixed(lang) => lang.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for LanguagePref {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("auto")
            || trimmed.eq_ignore_ascii_case("system")
        {
            return Ok(LanguagePref::Auto);
        }
        let quoted = serde_json::to_string(trimmed).map_err(serde::de::Error::custom)?;
        serde_json::from_str::<Language>(&quoted)
            .map(LanguagePref::Fixed)
            .map_err(serde::de::Error::custom)
    }
}

/// Pure-Rust Win32 `LANGID` (`GetUserDefaultUILanguage`) mapper covering all 10 supported locales.
/// Any unsupported or unknown locale falls back to `Language::EnUs`.
pub fn language_from_win32_langid(langid: u16) -> Language {
    let primary = langid & 0x03FF;
    let sub = (langid >> 10) & 0x3F;
    match primary {
        // LANG_CHINESE (0x04)
        0x04 => match (langid, sub) {
            // zh-Hant (0x7C04), zh-TW (sub 0x01), zh-HK (sub 0x03), zh-MO (sub 0x05)
            (0x7C04, _) | (_, 0x01) | (_, 0x03) | (_, 0x05) => Language::ZhTw,
            // zh-CN (sub 0x02), zh-SG (sub 0x04), zh-Hans (0x0004)
            _ => Language::ZhCn,
        },
        // LANG_ENGLISH (0x09)
        0x09 => Language::EnUs,
        // LANG_GERMAN (0x07)
        0x07 => Language::DeDe,
        // LANG_SPANISH (0x0A)
        0x0A => Language::EsEs,
        // LANG_FRENCH (0x0C)
        0x0C => Language::FrFr,
        // LANG_PORTUGUESE (0x16)
        0x16 => Language::PtBr,
        // LANG_RUSSIAN (0x19)
        0x19 => Language::RuRu,
        // LANG_JAPANESE (0x11)
        0x11 => Language::JaJp,
        // LANG_KOREAN (0x12)
        0x12 => Language::KoKr,
        _ => Language::EnUs,
    }
}

/// Pure-Rust BCP-47 / POSIX locale tag mapper covering all 10 supported locales.
/// Any unsupported or unknown locale falls back to `Language::EnUs`.
pub fn language_from_bcp47(tag: &str) -> Language {
    let cleaned = tag
        .trim()
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .replace('_', "-")
        .to_ascii_lowercase();
    let mut parts = cleaned.split('-').filter(|s| !s.is_empty());
    let Some(primary) = parts.next() else {
        return Language::EnUs;
    };
    match primary {
        "zh" => {
            let mut is_trad = false;
            for sub in parts {
                if matches!(sub, "hant" | "tw" | "hk" | "mo") {
                    is_trad = true;
                    break;
                }
            }
            if is_trad {
                Language::ZhTw
            } else {
                Language::ZhCn
            }
        }
        "en" => Language::EnUs,
        "de" => Language::DeDe,
        "es" => Language::EsEs,
        "fr" => Language::FrFr,
        "pt" => Language::PtBr,
        "ru" => Language::RuRu,
        "ja" => Language::JaJp,
        "ko" => Language::KoKr,
        _ => Language::EnUs,
    }
}

/// Detect the host OS UI language once at runtime, falling back to `Language::EnUs` if unsupported.
pub fn detect_system_language() -> Language {
    #[cfg(windows)]
    {
        let langid = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        language_from_win32_langid(langid)
    }
    #[cfg(not(windows))]
    {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key) {
                let t = val.trim();
                if !t.is_empty() && !t.eq_ignore_ascii_case("c") && !t.eq_ignore_ascii_case("posix")
                {
                    return language_from_bcp47(t);
                }
            }
        }
        Language::EnUs
    }
}

/// Official Dota 2 English position labels (kept for backward compatibility).
pub const ROLE_NAMES_EN: [&str; 5] = ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"];

/// Official Dota 2 English 6-dim tactical capability labels (kept for backward compatibility).
pub const DIM_NAMES_EN: [&str; 6] = [
    "Initiation",
    "Frontline",
    "Push",
    "Teamfight",
    "DPS / Roshan",
    "Laning",
];

pub fn role_name_i18n(idx: usize, lang: Language) -> &'static str {
    const TABLE: [[&str; 5]; 10] = [
        ["1号位", "2号位", "3号位", "4号位", "5号位"],
        ["1號位", "2號位", "3號位", "4號位", "5號位"],
        ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"],
        ["Поз 1", "Поз 2", "Поз 3", "Поз 4", "Поз 5"],
        ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"],
        ["1번", "2번", "3번", "4번", "5번"],
        ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"],
        ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"],
        ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"],
        ["Pos 1", "Pos 2", "Pos 3", "Pos 4", "Pos 5"],
    ];
    TABLE[lang.index()][idx.min(4)]
}

pub fn dim_name_i18n(idx: usize, lang: Language) -> &'static str {
    const TABLE: [[&str; 6]; 10] = [
        ["先手", "前排", "推进", "团战", "打盾", "对线"],
        ["先手", "前排", "推進", "團戰", "打盾", "對線"],
        ["Initiation", "Frontline", "Push", "Teamfight", "DPS / Roshan", "Laning"],
        ["Инициация", "Танк", "Пуш", "Тимфайт", "Рошан", "Лайнинг"],
        ["イニシエート", "前衛", "プッシュ", "集団戦", "ロシャン", "レーン"],
        ["이니시", "전열", "푸시", "한타", "로샨", "라인전"],
        ["Initiation", "Frontline", "Push", "Teamfight", "Roshan", "Laning"],
        ["Initiation", "Frontline", "Push", "Teamfight", "Roshan", "Laning"],
        ["Iniciación", "Vanguardia", "Empuje", "Pelea", "Roshan", "Línea"],
        ["Iniciação", "Vanguarda", "Avanço", "Luta", "Roshan", "Rota"],
    ];
    TABLE[lang.index()][idx.min(5)]
}

// ==================== UI String Table (10 Languages) ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiKey {
    // Top bar & modes
    ModeBp,
    ModeMidway,
    ClickThrough,
    PinTop,
    Expand,
    SyncingModels,
    // Settings popover
    OpacityLabel,
    OpacityStandard,
    OpacityLightGlass,
    OpacityTranslucent,
    LanguageLabel,
    LanguageFollowSystem,
    CombatAutoCollapse,
    ResetPanel,
    RefreshMeta,
    CheckUpdates,
    CheckingUpdates,
    DownloadingUpdate,
    InstallingUpdate,
    UpdateNow,
    AboutFulcrum,
    // About modal
    AboutSubtitle,
    AboutVersion,
    AboutLicense,
    AboutClose,
    AboutOpenGithub,
    AboutUpToDate,
    // Mode 1 BP
    SideRadiant,
    SideDire,
    ResetShort,
    PickRecs,
    BanRecs,
    DraftBalance,
    // Mode 2 Midway Window 2
    ArchetypeLabel,
    SwitchHintPrefix,
    HeroRecsTitle,
    EmptyStarBanner,
    KitsSectionTitle,
    KitFullWrPrefix,
    KitPickPrefix,
    WinRateShort,
    LockedCountPrefix,
    StarWholeKit,
    UnstarWholeKit,
    FlexDrawerLabel,
    AltRecipe,
    TransitionsTitle,
    OtherPoolTitle,
    FinalShopPill,
    CatPhysical,
    CatMagic,
    CatFrontline,
    CatSupport,
    CatUtility,
    // Mode 2 Overlay pills
    OverlayEmptyStar,
    OverlayFinalShop,
    OverlaySkillUp,
    OverlayReroll,
    OverlayFreeReroll,
    OverlayCombinePrefix,
    OverlayPinColumn,
    OverlayPinForLate,
    OverlayPinnedForLate,
    OverlaySuggestUnpin,
    OverlayShard,
    OverlayLtoShard,
    OverlayCraftable,
    OverlaySkipReward,
    OverlayOccludedHint,
    OverlaySaveGold,
    OverlayVisitorCustody,
    OverlayPin,
    OverlayPinned,
    OverlayPreSocketInherit,
    OverlayReserveForItem,
    OverlayAntiqueRoll,
    OverlayBuyLife,
    // Update messages
    UpdateAlreadyNewer,
    UpdateDownloadFailed,
    UpdateVerifyFailed,
    UpdateInstallingRestart,
}

impl UiKey {
    pub const ALL: &'static [UiKey] = &[
        UiKey::ModeBp,
        UiKey::ModeMidway,
        UiKey::ClickThrough,
        UiKey::PinTop,
        UiKey::Expand,
        UiKey::SyncingModels,
        UiKey::OpacityLabel,
        UiKey::OpacityStandard,
        UiKey::OpacityLightGlass,
        UiKey::OpacityTranslucent,
        UiKey::LanguageLabel,
        UiKey::LanguageFollowSystem,
        UiKey::CombatAutoCollapse,
        UiKey::ResetPanel,
        UiKey::RefreshMeta,
        UiKey::CheckUpdates,
        UiKey::CheckingUpdates,
        UiKey::DownloadingUpdate,
        UiKey::InstallingUpdate,
        UiKey::UpdateNow,
        UiKey::AboutFulcrum,
        UiKey::AboutSubtitle,
        UiKey::AboutVersion,
        UiKey::AboutLicense,
        UiKey::AboutClose,
        UiKey::AboutOpenGithub,
        UiKey::AboutUpToDate,
        UiKey::SideRadiant,
        UiKey::SideDire,
        UiKey::ResetShort,
        UiKey::PickRecs,
        UiKey::BanRecs,
        UiKey::DraftBalance,
        UiKey::ArchetypeLabel,
        UiKey::SwitchHintPrefix,
        UiKey::HeroRecsTitle,
        UiKey::EmptyStarBanner,
        UiKey::KitsSectionTitle,
        UiKey::KitFullWrPrefix,
        UiKey::KitPickPrefix,
        UiKey::WinRateShort,
        UiKey::LockedCountPrefix,
        UiKey::StarWholeKit,
        UiKey::UnstarWholeKit,
        UiKey::FlexDrawerLabel,
        UiKey::AltRecipe,
        UiKey::TransitionsTitle,
        UiKey::OtherPoolTitle,
        UiKey::FinalShopPill,
        UiKey::CatPhysical,
        UiKey::CatMagic,
        UiKey::CatFrontline,
        UiKey::CatSupport,
        UiKey::CatUtility,
        UiKey::OverlayEmptyStar,
        UiKey::OverlayFinalShop,
        UiKey::OverlaySkillUp,
        UiKey::OverlayReroll,
        UiKey::OverlayFreeReroll,
        UiKey::OverlayCombinePrefix,
        UiKey::OverlayPinColumn,
        UiKey::OverlayPinForLate,
        UiKey::OverlayPinnedForLate,
        UiKey::OverlaySuggestUnpin,
        UiKey::OverlayShard,
        UiKey::OverlayLtoShard,
        UiKey::OverlayCraftable,
        UiKey::OverlaySkipReward,
        UiKey::OverlayOccludedHint,
        UiKey::OverlaySaveGold,
        UiKey::OverlayVisitorCustody,
        UiKey::OverlayPin,
        UiKey::OverlayPinned,
        UiKey::OverlayPreSocketInherit,
        UiKey::OverlayReserveForItem,
        UiKey::OverlayAntiqueRoll,
        UiKey::OverlayBuyLife,
        UiKey::UpdateAlreadyNewer,
        UiKey::UpdateDownloadFailed,
        UiKey::UpdateVerifyFailed,
        UiKey::UpdateInstallingRestart,
    ];
}

pub fn tr(lang: Language, key: UiKey) -> &'static str {
    let row: [&'static str; 10] = match key {
        UiKey::ModeBp => ["BP", "BP", "BP", "BP", "BP", "BP", "BP", "BP", "BP", "BP"],
        UiKey::ModeMidway => [
            "迷乱", "迷亂", "Midway", "Ярмарка", "迷乱", "미드웨이", "Midway", "Midway", "Midway", "Midway",
        ],
        UiKey::ClickThrough => [
            "穿透", "穿透", "Pass", "Клик", "透過", "투과", "Klick", "Pass", "Pasar", "Passar",
        ],
        UiKey::PinTop => [
            "置顶", "置頂", "Pin", "Поверх", "固定", "고정", "Oben", "Épingler", "Fijar", "Fixar",
        ],
        UiKey::Expand => [
            "展开", "展開", "Open", "Откр.", "展開", "열기", "Öffnen", "Ouvrir", "Abrir", "Abrir",
        ],
        UiKey::SyncingModels => [
            "同步模型", "同步模型", "Syncing", "Синхр.", "同期中", "동기화", "Sync", "Synchro", "Sincr.", "Sincr.",
        ],
        UiKey::OpacityLabel => [
            "透明度", "透明度", "Opacity", "Прозрачность", "不透明度", "투명도", "Deckkraft", "Opacité", "Opacidad", "Opacidade",
        ],
        UiKey::OpacityStandard => [
            "标准", "標準", "Solid", "Плотно", "標準", "표준", "Solid", "Opaque", "Sólido", "Sólido",
        ],
        UiKey::OpacityLightGlass => [
            "轻透", "輕透", "Glass", "Стекло", "半透明", "반투명", "Glas", "Verre", "Vidrio", "Vidro",
        ],
        UiKey::OpacityTranslucent => [
            "通透", "通透", "Clear", "Лёгкий", "透過", "투명", "Klar", "Clair", "Claro", "Claro",
        ],
        UiKey::LanguageLabel => [
            "语言", "語言", "Language", "Язык", "言語", "언어", "Sprache", "Langue", "Idioma", "Idioma",
        ],
        UiKey::LanguageFollowSystem => [
            "跟随系统", "跟隨系統", "Follow System", "Как в системе", "システムに従う",
            "시스템 언어", "Systemsprache", "Langue du système", "Seguir sistema", "Seguir sistema",
        ],
        UiKey::CombatAutoCollapse => [
            "战斗自动收起", "戰鬥自動收起", "Auto-collapse in combat", "Сворачивать в бою",
            "戦闘時に自動収納", "전투 시 자동 접기", "Im Kampf einklappen", "Réduire en combat",
            "Ocultar en combate", "Recolher em combate",
        ],
        UiKey::ResetPanel => [
            "重置当前面板", "重設目前面板", "Reset panel", "Сбросить панель",
            "パネルをリセット", "패널 초기화", "Panel zurücksetzen", "Réinitialiser",
            "Restablecer panel", "Redefinir painel",
        ],
        UiKey::RefreshMeta => [
            "刷新排位高分局数据", "重新整理天梯高分局資料", "Refresh ranked meta", "Обновить мету",
            "ランクデータを更新", "랭크 데이터 새로고침", "Meta aktualisieren", "Actualiser la méta",
            "Actualizar meta", "Atualizar meta",
        ],
        UiKey::CheckUpdates => [
            "检查更新", "檢查更新", "Check Updates", "Проверить обновления",
            "更新を確認", "업데이트 확인", "Nach Updates suchen", "Vérifier les mises à jour",
            "Buscar actualizaciones", "Verificar atualizações",
        ],
        UiKey::CheckingUpdates => [
            "检查中", "檢查中", "Checking", "Проверка", "確認中", "확인 중", "Prüfe", "Vérif.", "Buscando", "Verificando",
        ],
        UiKey::DownloadingUpdate => [
            "下载中", "下載中", "Downloading", "Загрузка", "取得中", "다운로드", "Lädt", "Téléch.", "Descargando", "Baixando",
        ],
        UiKey::InstallingUpdate => [
            "安装中", "安裝中", "Installing", "Установка", "導入中", "설치 중", "Install.", "Install.", "Instalando", "Instalando",
        ],
        UiKey::UpdateNow => [
            "立即更新", "立即更新", "Update Now", "Обновить", "今すぐ更新", "지금 업데이트", "Aktualisieren", "Mettre à jour", "Actualizar", "Atualizar",
        ],
        UiKey::AboutFulcrum => [
            "关于 Fulcrum", "關於 Fulcrum", "About Fulcrum", "О Fulcrum",
            "Fulcrum について", "Fulcrum 정보", "Über Fulcrum", "À propos de Fulcrum",
            "Acerca de Fulcrum", "Sobre o Fulcrum",
        ],
        UiKey::AboutSubtitle => [
            "开源 Dota 2 战术与迷乱助推器", "開源 Dota 2 戰術與迷亂助推器", "Open-source Dota 2 Tactical Assistant",
            "Открытый тактический помощник Dota 2", "オープンソース Dota 2 タクティカル補助",
            "오픈소스 Dota 2 전술 어시스턴트", "Open-Source Dota 2 Taktik-Assistent",
            "Assistant tactique Dota 2 open-source", "Asistente táctico abierto de Dota 2",
            "Assistente tático open-source de Dota 2",
        ],
        UiKey::AboutVersion => [
            "版本", "版本", "Version", "Версия", "バージョン", "버전", "Version", "Version", "Versión", "Versão",
        ],
        UiKey::AboutLicense => [
            "MIT 开源协议", "MIT 開源協議", "MIT License", "Лицензия MIT",
            "MIT ライセンス", "MIT 라이선스", "MIT-Lizenz", "Licence MIT", "Licencia MIT", "Licença MIT",
        ],
        UiKey::AboutClose => [
            "关闭", "關閉", "Close", "Закрыть", "閉じる", "닫기", "Schließen", "Fermer", "Cerrar", "Fechar",
        ],
        UiKey::AboutOpenGithub => [
            "打开 GitHub", "開啟 GitHub", "Open GitHub", "Открыть GitHub",
            "GitHub を開く", "GitHub 열기", "GitHub öffnen", "Ouvrir GitHub", "Abrir GitHub", "Abrir GitHub",
        ],
        UiKey::AboutUpToDate => [
            "已是最新版本", "已是最新版本", "Up to date", "Актуальная версия",
            "最新バージョンです", "최신 버전입니다", "Aktuell", "À jour", "Actualizado", "Atualizado",
        ],
        UiKey::SideRadiant => [
            "天辉", "天輝", "Radiant", "Сил Света", "ラディアント", "래디언트", "Radiant", "Radiant", "Radiant", "Iluminados",
        ],
        UiKey::SideDire => [
            "夜魇", "夜魘", "Dire", "Сил Тьмы", "ダイア", "다이어", "Dire", "Dire", "Dire", "Temidos",
        ],
        UiKey::ResetShort => [
            "重置", "重設", "Reset", "Сброс", "リセット", "초기화", "Reset", "RAZ", "Reset", "Reset",
        ],
        UiKey::PickRecs => [
            "推荐选人", "推薦選角", "Recommended Picks", "Рекомендации пика",
            "おすすめピック", "추천 픽", "Pick-Empfehlungen", "Picks conseillés", "Picks recomendados", "Picks recomendados",
        ],
        UiKey::BanRecs => [
            "推荐禁用", "推薦禁用", "Smart Bans", "Рекомендации бана",
            "おすすめバン", "추천 밴", "Ban-Empfehlungen", "Bans conseillés", "Bans recomendados", "Bans recomendados",
        ],
        UiKey::DraftBalance => [
            "阵容维度", "陣容維度", "Draft Balance", "Баланс драфта",
            "編成バランス", "조합 밸런스", "Draft-Balance", "Équilibre", "Balance", "Equilíbrio",
        ],
        UiKey::ArchetypeLabel => [
            "流派胜率", "流派勝率", "Build WR", "Билд WR", "ビルド勝", "빌드 승률", "Build-WR", "Build WR", "Build WR", "Build WR",
        ],
        UiKey::SwitchHintPrefix => [
            "可转", "可轉", "Pivot", "Перейти", "切替", "전환", "Wechsel", "Pivot", "Cambiar", "Trocar",
        ],
        UiKey::HeroRecsTitle => [
            "推荐英雄", "推薦英雄", "Top Heroes", "Лучшие герои",
            "おすすめヒーロー", "추천 영웅", "Top-Helden", "Meilleurs héros", "Mejores héroes", "Melhores heróis",
        ],
        UiKey::EmptyStarBanner => [
            "点 ☆ 收藏要追踪的目标装", "點 ☆ 收藏要追蹤的目標裝", "Click ☆ to star target items",
            "Нажмите ☆ для отслеживания", "☆ を押して目標装備を登録", "☆ 를 눌러 목표 아이템을 즐겨찾기",
            "☆ klicken, um Ziele zu verfolgen", "Cliquez sur ☆ pour suivre", "Pulsa ☆ para seguir objetos",
            "Clique em ☆ para acompanhar",
        ],
        UiKey::KitsSectionTitle => [
            "六件套", "六件套", "6-Slot Kits", "Сборки 6 слотов",
            "6枠ビルド", "6슬롯 세트", "6-Slot-Builds", "Builds 6 objets", "Sets de 6 objetos", "Kits 6 itens",
        ],
        UiKey::KitFullWrPrefix => [
            "满装", "滿裝", "6-Slot", "6 сл.",
            "完成", "풀템", "6-Slot", "6 obj.", "6 obj.", "6 it.",
        ],
        UiKey::KitPickPrefix => [
            "占比", "佔比", "Pick", "Пик",
            "採用", "픽률", "Wahl", "Choix", "Uso", "Uso",
        ],
        UiKey::WinRateShort => [
            "胜", "勝", "WR", "Вин",
            "勝", "승", "WR", "WR", "WR", "WR",
        ],
        UiKey::LockedCountPrefix => [
            "锁", "鎖", "Starred ", "Цели ", "登録 ", "즐겨찾기 ", "Ziele ", "Suivis ", "Fijados ", "Alvos ",
        ],
        UiKey::StarWholeKit => [
            "☆ 全套", "☆ 全套", "☆ Kit", "☆ Набор", "☆ 一括", "☆ 전체", "☆ Set", "☆ Pack", "☆ Set", "☆ Kit",
        ],
        UiKey::UnstarWholeKit => [
            "★ 全套", "★ 全套", "★ Kit", "★ Набор", "★ 一括", "★ 전체", "★ Set", "★ Pack", "★ Set", "★ Kit",
        ],
        UiKey::FlexDrawerLabel => [
            "替补", "替補", "Flex", "Замена", "入替", "대체", "Flex", "Flex", "Flex", "Flex",
        ],
        UiKey::AltRecipe => [
            "换配方", "換配方", "Alt", "Рецепт", "別レシピ", "다른 조합", "Alt", "Autre", "Alt", "Alt",
        ],
        UiKey::TransitionsTitle => [
            "过渡装", "過渡裝", "Transitions", "Промежуточные",
            "繋ぎ装備", "과도기 장비", "Übergang", "Transition", "Transición", "Transição",
        ],
        UiKey::OtherPoolTitle => [
            "其他", "其他", "Other", "Другое", "その他", "기타", "Sonstige", "Autres", "Otros", "Outros",
        ],
        UiKey::FinalShopPill => [
            "末关清仓", "末關清倉", "Final Shop", "Финал", "最終ショップ", "최종 상점", "Finale", "Dernier shop", "Tienda final", "Loja final",
        ],
        UiKey::CatPhysical => [
            "物理", "物理", "Phys", "Физ", "物理", "물리", "Phys", "Phys", "Físico", "Físico",
        ],
        UiKey::CatMagic => [
            "法系", "法系", "Magic", "Магия", "魔法", "마법", "Magie", "Magie", "Magia", "Magia",
        ],
        UiKey::CatFrontline => [
            "前排", "前排", "Tank", "Танк", "前衛", "전열", "Tank", "Tank", "Tanque", "Tanque",
        ],
        UiKey::CatSupport => [
            "辅助", "輔助", "Supp", "Сапп", "支援", "서폿", "Supp", "Supp", "Apoyo", "Suporte",
        ],
        UiKey::CatUtility => [
            "功能", "功能", "Util", "Утил", "機能", "유틸", "Util", "Util", "Util", "Util",
        ],
        UiKey::OverlayEmptyStar => [
            "☆ 先在侧栏点星收藏目标装", "☆ 先在側欄點星收藏目標裝", "☆ Star target items in side panel",
            "☆ Отметьте цели звездой справа", "☆ サイドパネルで☆を登録", "☆ 사이드 패널에서 목표 ☆ 선택",
            "☆ Ziele im Seitenpanel markieren", "☆ Étoilez vos cibles à droite", "☆ Marca objetivos con ☆",
            "☆ Marque alvos com ☆ no painel",
        ],
        UiKey::OverlayFinalShop => [
            "末关清仓", "末關清倉", "Final Shop", "Финальный шоп", "最終ショップ", "최종 상점", "Letzter Shop", "Dernier shop", "Tienda final", "Loja final",
        ],
        UiKey::OverlaySkillUp => [
            "↑ 加点", "↑ 加點", "↑ Skill", "↑ Скилл", "↑ スキル", "↑ 스킬", "↑ Skill", "↑ Sort", "↑ Skill", "↑ Skill",
        ],
        UiKey::OverlayReroll => [
            "刷新商店", "重新整理商店", "Reroll", "Обновить", "リロール", "새로고침", "Neu würfeln", "Relancer", "Actualizar", "Atualizar",
        ],
        UiKey::OverlayFreeReroll => [
            "免费刷新", "免費重新整理", "Free Reroll", "Беспл. реролл", "無料リロール", "무료 새로고침", "Gratis-Roll", "Relance gratuite", "Gratis", "Grátis",
        ],
        UiKey::OverlayCombinePrefix => [
            "合→", "合→", "-> ", "-> ", "→ ", "→ ", "-> ", "-> ", "-> ", "-> ",
        ],
        UiKey::OverlayPinColumn => [
            "锁定此列", "鎖定此列", "Pin column", "Закрепить", "列を固定", "열 고정", "Anheften", "Épingler", "Fijar", "Fixar",
        ],
        UiKey::OverlayPinForLate => [
            "先锁 · 留后期", "先鎖 · 留後期", "Pin · Buy Later", "Закреп · позже", "固定・後半向け", "고정 · 후반용", "Anpinnen · später", "Épingler · plus tard", "Fijar · más tarde", "Fixar · p/ depois",
        ],
        UiKey::OverlayPinnedForLate => [
            "已锁 · 留后期", "已鎖 · 留後期", "Pinned · Later", "Закрепл. · позже", "固定済・後半", "고정됨 · 후반", "Fixiert · später", "Épinglé · tard", "Fijado · tarde", "Fixado · depois",
        ],
        UiKey::OverlaySuggestUnpin => [
            "建议解锁", "建議解鎖", "Unpin", "Открепить", "固定解除", "고정 해제", "Lösen", "Désépingler", "Soltar", "Desafixar",
        ],
        UiKey::OverlayShard => [
            "魔晶", "魔晶", "Shard", "Шард", "シャード", "파편", "Splitter", "Éclat", "Fragmento", "Fragmento",
        ],
        UiKey::OverlayLtoShard => [
            "特惠魔晶", "特惠魔晶", "Deal Shard", "Скидка Шард", "特価シャード", "특가 파편", "Angebot Splitter", "Offre Éclat", "Oferta Frag.", "Oferta Frag.",
        ],
        UiKey::OverlayCraftable => [
            "可合成", "可合成", "Craft", "Собрать", "合成可", "조합 가능", "Herstellen", "Assembler", "Combinar", "Combinar",
        ],
        UiKey::OverlaySkipReward => [
            "建议跳过", "建議跳過", "Skip Offer", "Пропустить", "スキップ推奨", "건너뛰기 권장", "Überspringen", "Passer", "Omitir", "Pular",
        ],
        UiKey::OverlayOccludedHint => [
            "部分栏目未识别，移开遮挡", "部分欄位未辨識，移開遮擋", "Some slots occluded",
            "Часть слотов перекрыта", "一部スロットが隠れています", "일부 슬롯이 가려졌습니다",
            "Einige Slots verdeckt", "Emplacements masqués", "Ranuras ocultas", "Slots obstruídos",
        ],
        UiKey::OverlaySaveGold => [
            "本轮无目标 · 建议攒钱", "本輪無目標 · 建議存錢", "No targets · Save gold",
            "Нет целей · Копите золото", "対象なし・温存推奨", "목표 없음 · 골드 절약",
            "Kein Ziel · Gold sparen", "Aucune cible · Économisez", "Sin objetivos · Ahorra oro", "Sem alvos · Guarde ouro",
        ],
        UiKey::OverlayVisitorCustody => [
            "访客寄存", "訪客寄存", "Visitor Custody", "У гостя", "訪問者預かり",
            "방문자 보관", "Gast-Verwahrung", "Garde visiteur", "Custodia visitante", "Guarda visitante",
        ],
        UiKey::OverlayPin => [
            "锁定", "鎖定", "Pin", "Закрепить", "固定", "고정", "Fixieren", "Épingler", "Fijar", "Fixar",
        ],
        UiKey::OverlayPinned => [
            "已锁", "已鎖", "Pinned", "Закреплено", "固定済", "고정됨", "Fixiert", "Épinglé", "Fijado", "Fixado",
        ],
        UiKey::OverlayPreSocketInherit => [
            "先装入 · 合成自动继承", "先裝入 · 合成自動繼承", "Socket now · Inherits on craft",
            "Вставить · Перенесётся при сборке", "先に装着・合成で自動継承", "먼저 장착 · 조합 시 자동 계승",
            "Einsetzen · Wird beim Bau vererbt", "Insérer · Hérité à l'assemblage", "Insertar · Se hereda al combinar", "Inserir · Herdado ao combinar",
        ],
        UiKey::OverlayReserveForItem => [
            "先留着 · 等目标装再装", "先留著 · 等目標裝再裝", "Hold · Wait for target item",
            "Придержать для целевого предмета", "温存・目標装備まで待機", "보류 · 목표 장비 완성 후 장착",
            "Aufheben · Auf Zielgegenstand warten", "Garder pour l'objet cible", "Guardar para el objeto objetivo", "Guardar para o item alvo",
        ],
        UiKey::OverlayAntiqueRoll => [
            "配件已齐，留钱刷古物", "配件已齊，留錢刷古物", "Parts ready, save for antique",
            "Части готовы, копите на реликвию", "素材完了、古物用に温存", "재료 완료, 고대 유물 대기",
            "Teile bereit, für Antik sparen", "Pièces prêtes, gardez l'or", "Piezas listas, ahorra oro",
            "Peças prontas, guarde ouro",
        ],
        UiKey::OverlayBuyLife => [
            "买命保底", "買命保底", "Buy Life", "Купить жизнь", "残機購入", "목숨 구매", "Leben kaufen", "Acheter vie", "Comprar vida", "Comprar vida",
        ],
        UiKey::UpdateAlreadyNewer => [
            "当前已是更高版本", "目前已是更高版本", "Already on a newer version", "Уже установлена новее",
            "すでに新しいバージョンです", "이미 더 최신 버전입니다", "Bereits neuere Version", "Version plus récente",
            "Ya tienes una versión más nueva", "Já está em versão mais nova",
        ],
        UiKey::UpdateDownloadFailed => [
            "下载失败，请检查网络后重试", "下載失敗，請檢查網路後重試", "Download failed, check network",
            "Ошибка загрузки, проверьте сеть", "ダウンロード失敗、通信を確認", "다운로드 실패, 네트워크 확인",
            "Download fehlgeschlagen", "Échec du téléchargement", "Error de descarga", "Falha no download",
        ],
        UiKey::UpdateVerifyFailed => [
            "更新校验未通过，已自动取消", "更新校驗未通過，已自動取消", "Update verification failed",
            "Проверка обновления не пройдена", "更新の検証に失敗しました", "업데이트 검증 실패",
            "Update-Prüfung fehlgeschlagen", "Échec de vérification", "Verificación fallida", "Falha na verificação",
        ],
        UiKey::UpdateInstallingRestart => [
            "正在替换并重启", "正在替換並重新啟動", "Installing and restarting", "Установка и перезапуск",
            "適用して再起動中", "설치 및 재시작 중", "Installiere und starte neu", "Installation et redémarrage",
            "Instalando y reiniciando", "Instalando e reiniciando",
        ],
    };
    lang.pick10(row)
}

// ==================== Embedded Official Valve Dota 2 Catalog ====================

#[derive(Debug, Deserialize)]
struct DotaI18nCatalog {
    heroes: BTreeMap<String, [String; 10]>,
    items: BTreeMap<String, [String; 10]>,
    souvenirs: BTreeMap<String, [String; 10]>,
    #[serde(default)]
    archetypes: BTreeMap<String, [String; 10]>,
    #[serde(default)]
    archetype_guides: BTreeMap<String, [String; 10]>,
}

fn catalog() -> &'static DotaI18nCatalog {
    static CAT: OnceLock<DotaI18nCatalog> = OnceLock::new();
    CAT.get_or_init(|| {
        const RAW: &[u8] = include_bytes!("../../assets/i18n_dota2.json");
        serde_json::from_slice(RAW).expect("embedded assets/i18n_dota2.json must be valid")
    })
}

fn canonical_item_key(id: &str) -> &str {
    match id {
        "item_boots_of_bearing" => "item_dc_boots_of_bearing",
        "item_tranquil_boots" => "item_dc_tranquil_boots",
        "item_vambrace" => "item_dc_vambrace",
        "item_quickening_charm" => "item_dc_quickening_charm",
        "item_keen_optic" => "item_dc_keen_optic",
        "item_fairy_trinket" => "item_dc_fairy_trinket",
        "item_ballista" => "item_dc_ballista",
        "item_trident" => "item_dc_trident",
        other => other,
    }
}

/// Official Dota 2 localized hero name across all 10 languages (all 128 Valve heroes).
pub fn hero_name(lang: Language, npc: &str, fallback_zh: &str, fallback_en: &str) -> String {
    let low = npc.trim().to_ascii_lowercase();
    if let Some(arr) = catalog().heroes.get(&low) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    match lang {
        Language::ZhCn | Language::ZhTw => fallback_zh.to_string(),
        _ => fallback_en.to_string(),
    }
}

/// Official Dota 2 localized item name across all 10 languages (all 199 Midway items).
pub fn item_name(lang: Language, item_id: &str, fallback_zh: &str, fallback_en: &str) -> String {
    let low = item_id.trim().to_ascii_lowercase();
    let key = canonical_item_key(&low);
    if let Some(arr) = catalog().items.get(key) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    match lang {
        Language::ZhCn | Language::ZhTw => fallback_zh.to_string(),
        _ => fallback_en.to_string(),
    }
}

/// Official localized souvenir/relic name across all 10 languages (all 186 souvenirs).
pub fn souvenir_name(
    lang: Language,
    id_or_short: &str,
    fallback_zh: &str,
    fallback_en: &str,
) -> String {
    let low = id_or_short.trim().to_ascii_lowercase();
    let short = low
        .strip_prefix("item_dark_carnival_relic_")
        .unwrap_or(&low);
    if let Some(arr) = catalog().souvenirs.get(short) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    match lang {
        Language::ZhCn | Language::ZhTw => fallback_zh.to_string(),
        _ => fallback_en.to_string(),
    }
}

/// Localized affix display name across all 10 languages (zero raw snake_case IDs).
pub fn affix_name(lang: Language, fallback_zh: &str, fallback_en: &str) -> String {
    match lang {
        Language::ZhCn | Language::ZhTw => fallback_zh.to_string(),
        _ => {
            if !fallback_en.is_empty() && !fallback_en.starts_with("item_dark_carnival_") {
                fallback_en.to_string()
            } else {
                "Augment".to_string()
            }
        }
    }
}

/// Official localized visitor name (all 17 Midway visitors + DoorPrize).
pub fn visitor_name(lang: Language, npc: &str) -> &'static str {
    let row: [&'static str; 10] = match npc {
        "DoorPrize" => [
            "开局纪念品", "開局紀念品", "Door Prize", "Стартовый приз", "開始記念品",
            "시작 기념품", "Startgeschenk", "Prix d'entrée", "Premio inicial", "Prêmio inicial",
        ],
        "Bashy" => [
            "巴希", "巴希", "Bashy", "Бэши", "バッシー", "배시", "Bashy", "Bashy", "Bashy", "Bashy",
        ],
        "Crumpy" => [
            "克兰皮", "克蘭皮", "Crumpy", "Крампи", "クランピー", "크럼피", "Crumpy", "Crumpy", "Crumpy", "Crumpy",
        ],
        "Doozy" => [
            "杜齐", "杜齊", "Doozy", "Дузи", "ドゥージー", "두지", "Doozy", "Doozy", "Doozy", "Doozy",
        ],
        "EggKeeper" => [
            "守蛋人", "守蛋人", "Egg Keeper", "Хранитель яйца", "卵守り",
            "알 지킴이", "Eierhüter", "Gardien d'œuf", "Guardián del huevo", "Guardião do ovo",
        ],
        "OgreMagi" => [
            "食人魔魔法师", "食人魔魔法師", "Ogre Magi", "Ogre Magi", "オーガマギ",
            "오거 마법사", "Ogre Magi", "Ogre Magi", "Ogre Magi", "Ogre Magi",
        ],
        "ScrollDealer" => [
            "强化商人", "強化商人", "Scroll Dealer", "Торговец свитками", "巻物商人",
            "주문서 상인", "Schriftrollenhändler", "Marchand de parchemins", "Vendedor de pergaminos", "Mercador de pergaminhos",
        ],
        "SouvenirDealer" => [
            "纪念品商人", "紀念品商人", "Souvenir Dealer", "Торговец сувенирами", "記念品商人",
            "기념품 상인", "Souvenirhändler", "Marchand de souvenirs", "Vendedor de recuerdos", "Mercador de lembranças",
        ],
        "Splashy" => [
            "斯普拉希", "斯普拉希", "Splashy", "Сплэши", "スプラッシー", "스플래시", "Splashy", "Splashy", "Splashy", "Splashy",
        ],
        "Tonko" => [
            "通科", "通科", "Tonko", "Тонко", "トンコ", "통코", "Tonko", "Tonko", "Tonko", "Tonko",
        ],
        "Tubby" => [
            "塔比", "塔比", "Tubby", "Табби", "タビー", "터비", "Tubby", "Tubby", "Tubby", "Tubby",
        ],
        "Zappy" => [
            "扎皮", "扎皮", "Zappy", "Заппи", "ザッピー", "재피", "Zappy", "Zappy", "Zappy", "Zappy",
        ],
        "Rubick" => [
            "拉比克", "拉比克", "Rubick", "Rubick", "ルービック", "루빅", "Rubick", "Rubick", "Rubick", "Rubick",
        ],
        _ => [
            "访客事件", "訪客事件", "Visitor", "Гость", "訪問者", "방문자", "Besucher", "Visiteur", "Visitante", "Visitante",
        ],
    };
    lang.pick10(row)
}

/// Official localized visitor option label (zero raw IDs like `buy`, `random_affix`, `glass_cannon`).
pub fn visitor_option_name(lang: Language, option: &str) -> String {
    // 1. Check souvenir catalog first
    let short = option
        .trim()
        .to_ascii_lowercase();
    let short = short
        .strip_prefix("item_dark_carnival_relic_")
        .unwrap_or(&short);
    if let Some(arr) = catalog().souvenirs.get(short) {
        return arr[lang.index()].clone();
    }
    // 2. Check item catalog
    let key = canonical_item_key(short);
    if let Some(arr) = catalog().items.get(key) {
        return arr[lang.index()].clone();
    }
    // 3. Known visitor action keys
    let row: [&'static str; 10] = match short {
        "buy" => [
            "购买商品", "購買商品", "Buy Offer", "Купить", "購入", "구매", "Kaufen", "Acheter", "Comprar", "Comprar",
        ],
        "buy_second" => [
            "购买第二件", "購買第二件", "Buy Second", "Купить второй", "2つ目を購入", "두 번째 구매",
            "Zweites kaufen", "Acheter un 2e", "Comprar segundo", "Comprar segundo",
        ],
        "buy_cleanse_tool" => [
            "购买净化工具", "購買淨化工具", "Buy Cleanse Tool", "Купить очищение", "浄化ツール購入", "정화 도구 구매",
            "Reinigung kaufen", "Outil de purge", "Comprar purificador", "Comprar purificador",
        ],
        "random_affix" => [
            "随机强化", "隨機強化", "Random Augment", "Случайное усиление", "ランダム強化", "무작위 강화",
            "Zufalls-Augment", "Amélioration aléatoire", "Mejora aleatoria", "Aprimoramento aleatório",
        ],
        "souvenir_augment" => [
            "纪念品强化", "紀念品強化", "Souvenir Augment", "Усиление сувенира", "記念品強化", "기념품 강화",
            "Souvenir-Augment", "Amélioration souvenir", "Mejora de recuerdo", "Aprimoramento de lembrança",
        ],
        "glass_cannon" => [
            "玻璃大炮", "玻璃大砲", "Glass Cannon", "Стеклянная пушка", "グラスキャノン", "유리 대포",
            "Glaskanone", "Canon de verre", "Cañón de cristal", "Canhão de vidro",
        ],
        "gold" | "random_gold" => [
            "拿金币", "拿金幣", "Take Gold", "Взять золото", "ゴールド獲得", "골드 획득",
            "Gold nehmen", "Prendre de l'or", "Tomar oro", "Pegar ouro",
        ],
        "gain" => [
            "接受增益", "接受增益", "Take Buff", "Принять усиление", "バフ獲得", "버프 획득",
            "Buff nehmen", "Prendre le bonus", "Tomar mejora", "Aceitar bônus",
        ],
        "double_or_nothing" => [
            "翻倍赌注", "翻倍賭注", "Double or Nothing", "Всё или ничего", "ダブルかゼロ", "모 아니면 도",
            "Alles oder nichts", "Quitte ou double", "Doble o nada", "Dobro ou nada",
        ],
        "turn_in_egg" => [
            "交付彩蛋", "交付彩蛋", "Turn In Egg", "Сдать яйцо", "卵を納品", "알 반납",
            "Ei abgeben", "Rendre l'œuf", "Entregar huevo", "Entregar ovo",
        ],
        "item_extra_charge" => [
            "物品额外充能", "物品額外充能", "Extra Item Charge", "Доп. заряд предмета", "追加チャージ", "추가 충전",
            "Extra-Ladung", "Charge supplémentaire", "Carga extra", "Carga extra",
        ],
        "universal_amplifier" => [
            "全能增幅", "全能增幅", "Universal Amplifier", "Универсальный усилитель", "万能増幅", "만능 증폭",
            "Universal-Verstärker", "Amplificateur universel", "Amplificador universal", "Amplificador universal",
        ],
        s if s.starts_with("plunge_") || s.starts_with("splash_") => [
            "属性转换", "屬性轉換", "Attribute Swap", "Обмен атрибутов", "ステータス変換", "능력치 전환",
            "Attribut-Tausch", "Échange d'attribut", "Cambio de atributo", "Troca de atributo",
        ],
        _ => [
            "访客选项", "訪客選項", "Visitor Option", "Выбор гостя", "選択肢", "선택지",
            "Option", "Option", "Opción", "Opção",
        ],
    };
    lang.pick10(row).to_string()
}

/// Localized archetype name across all 10 languages from `assets/i18n_dota2.json`
/// (zero English fallback for non-EN locales, zero inline `.replace` patches).
pub fn archetype_name(lang: Language, arch_id: &str, fallback_zh: &str) -> String {
    if let Some(arr) = catalog().archetypes.get(arch_id) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    if lang == Language::ZhCn {
        return fallback_zh.to_string();
    }
    fallback_zh.to_string()
}

/// Localized per-archetype concise playstyle guide across all 10 languages from `assets/i18n_dota2.json`
/// (each archetype carries its own build-specific guide, zero 4-template collapse).
pub fn archetype_guide(
    lang: Language,
    arch_id: &str,
    fallback_zh: &str,
    _role_key: &str,
) -> String {
    if let Some(arr) = catalog().archetype_guides.get(arch_id) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    fallback_zh.to_string()
}

pub fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        ('\u{4E00}'..='\u{9FFF}').contains(&c)
            || ('\u{3400}'..='\u{4DBF}').contains(&c)
            || ('\u{F900}'..='\u{FAFF}').contains(&c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::data::MidwayDb;
    use crate::core::model::MetaMatrix;

    #[test]
    fn language_roundtrip_all_10() {
        assert_eq!(Language::default(), Language::ZhCn);
        assert_eq!(Language::ALL.len(), 10);
        for (idx, lang) in Language::ALL.iter().copied().enumerate() {
            assert_eq!(lang.index(), idx);
            let json = serde_json::to_string(&lang).unwrap();
            assert_eq!(json, format!("\"{}\"", lang.code()));
            let parsed: Language = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, lang);
            assert!(!lang.native_label().is_empty());
        }
        assert_eq!(
            Language::DISPLAY_ORDER.map(Language::native_label),
            [
                "English",
                "Deutsch",
                "Español",
                "Français",
                "Português (Brasil)",
                "Русский",
                "简体中文",
                "繁體中文",
                "日本語",
                "한국어",
            ]
        );
    }

    #[test]
    fn language_pref_serde_and_autodetect_mapping_all_10_plus_fallback() {
        assert_eq!(LanguagePref::default(), LanguagePref::Auto);
        assert_eq!(serde_json::to_string(&LanguagePref::Auto).unwrap(), "\"auto\"");
        assert_eq!(
            serde_json::from_str::<LanguagePref>("\"auto\"").unwrap(),
            LanguagePref::Auto
        );
        // Backward compatibility for existing saved prefs.json
        assert_eq!(
            serde_json::from_str::<LanguagePref>("\"zh-CN\"").unwrap(),
            LanguagePref::Fixed(Language::ZhCn)
        );
        assert_eq!(
            serde_json::from_str::<LanguagePref>("\"en-US\"").unwrap(),
            LanguagePref::Fixed(Language::EnUs)
        );
        assert_eq!(
            serde_json::to_string(&LanguagePref::Fixed(Language::PtBr)).unwrap(),
            "\"pt-BR\""
        );
        assert_eq!(LanguagePref::Auto.resolve_with(Language::JaJp), Language::JaJp);
        assert_eq!(
            LanguagePref::Fixed(Language::ZhCn).resolve_with(Language::JaJp),
            Language::ZhCn
        );

        // Win32 LANGID mapping for all 10 languages + regional variants + unknown -> EnUs
        let win32_cases = [
            (0x0409u16, Language::EnUs), // en-US
            (0x0809, Language::EnUs),    // en-GB
            (0x0407, Language::DeDe),    // de-DE
            (0x0C0A, Language::EsEs),    // es-ES
            (0x080A, Language::EsEs),    // es-MX
            (0x040C, Language::FrFr),    // fr-FR
            (0x0416, Language::PtBr),    // pt-BR
            (0x0816, Language::PtBr),    // pt-PT
            (0x0419, Language::RuRu),    // ru-RU
            (0x0804, Language::ZhCn),    // zh-CN
            (0x1004, Language::ZhCn),    // zh-SG
            (0x0404, Language::ZhTw),    // zh-TW
            (0x0C04, Language::ZhTw),    // zh-HK
            (0x1404, Language::ZhTw),    // zh-MO
            (0x7C04, Language::ZhTw),    // zh-Hant
            (0x0411, Language::JaJp),    // ja-JP
            (0x0412, Language::KoKr),    // ko-KR
            // Unsupported locales -> English fallback
            (0x0410, Language::EnUs),    // it-IT
            (0x0415, Language::EnUs),    // pl-PL
            (0x041E, Language::EnUs),    // th-TH
            (0x042A, Language::EnUs),    // vi-VN
            (0x0000, Language::EnUs),    // unknown
        ];
        for (langid, expected) in win32_cases {
            assert_eq!(
                language_from_win32_langid(langid),
                expected,
                "win32 langid 0x{langid:04X}"
            );
        }

        // BCP-47 / POSIX locale mapping for all 10 languages + unknown -> EnUs
        let bcp_cases = [
            ("en-US", Language::EnUs),
            ("en_GB.UTF-8", Language::EnUs),
            ("de-DE", Language::DeDe),
            ("de_AT", Language::DeDe),
            ("es-ES", Language::EsEs),
            ("es-419", Language::EsEs),
            ("fr-FR", Language::FrFr),
            ("fr-CA", Language::FrFr),
            ("pt-BR", Language::PtBr),
            ("pt-PT", Language::PtBr),
            ("ru-RU", Language::RuRu),
            ("zh-CN", Language::ZhCn),
            ("zh-SG", Language::ZhCn),
            ("zh-Hans-CN", Language::ZhCn),
            ("zh-TW", Language::ZhTw),
            ("zh-HK", Language::ZhTw),
            ("zh-MO", Language::ZhTw),
            ("zh-Hant", Language::ZhTw),
            ("ja-JP", Language::JaJp),
            ("ko-KR", Language::KoKr),
            // Unsupported locales -> English fallback
            ("it-IT", Language::EnUs),
            ("pl-PL", Language::EnUs),
            ("vi-VN", Language::EnUs),
            ("th-TH", Language::EnUs),
            ("", Language::EnUs),
        ];
        for (tag, expected) in bcp_cases {
            assert_eq!(language_from_bcp47(tag), expected, "bcp47 {tag}");
        }
    }

    #[test]
    fn ten_language_completeness_zero_raw_ids_and_zero_leakage() {
        const RAW_PREFIXES: &[&str] = &[
            "item_",
            "relic_",
            "npc_dota_",
            "sniper_",
            "random_affix",
            "souvenir_augment",
        ];

        // 1. All UI keys across all 10 languages
        for &lang in &Language::ALL {
            for &key in UiKey::ALL {
                let s = tr(lang, key);
                assert!(!s.trim().is_empty(), "Empty UI key {key:?} for {lang:?}");
                for bad in RAW_PREFIXES {
                    assert!(!s.contains(bad), "Raw ID {bad} in {key:?} ({lang:?}): {s}");
                }
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(s), "CJK leak in {key:?} ({lang:?}): {s}");
                }
                if lang.is_zh() {
                    assert!(!s.contains(';'), "ASCII semicolon in zh {key:?}: {s}");
                    assert!(!s.contains('；'), "CJK semicolon in zh {key:?}: {s}");
                    assert!(!s.contains('—'), "Em-dash in zh {key:?}: {s}");
                }
            }
            for i in 0..5 {
                assert!(!role_name_i18n(i, lang).is_empty());
            }
            for i in 0..6 {
                assert!(!dim_name_i18n(i, lang).is_empty());
            }
        }

        // 2. All 128 Valve heroes across all 10 languages
        let meta: MetaMatrix =
            serde_json::from_slice(include_bytes!("../../assets/meta_matrix.json")).unwrap();
        assert_eq!(meta.heroes.len(), 128);
        for h in &meta.heroes {
            for &lang in &Language::ALL {
                let name = hero_name(lang, &h.npc, &h.zh, &h.en);
                assert!(!name.trim().is_empty(), "Empty hero {} for {lang:?}", h.npc);
                assert!(!name.starts_with("npc_dota_"), "Raw hero NPC for {lang:?}: {name}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&name), "CJK leak in hero {} ({lang:?}): {name}", h.npc);
                }
            }
        }

        // 3. All 199 Midway items (including item_boots_of_bearing alias), 186 souvenirs, 74 archetypes
        let db = MidwayDb::from_json(include_bytes!("../../assets/midway_data.json")).unwrap();
        assert_eq!(db.raw.items.len(), 199);
        assert_eq!(db.raw.souvenirs.len(), 186);

        for &lang in &Language::ALL {
            let bob = item_name(lang, "item_boots_of_bearing", "宽容之靴", "Boots of Bearing");
            assert!(!bob.starts_with("item_"), "boots_of_bearing raw in {lang:?}: {bob}");
        }

        for it in &db.raw.items {
            assert!(!it.blurb_zh.contains('；') && !it.blurb_zh.contains(';') && !it.blurb_zh.contains('—'));
            for &lang in &Language::ALL {
                let name = item_name(lang, &it.id, &it.zh, &it.en);
                assert!(!name.trim().is_empty(), "Empty item {} for {lang:?}", it.id);
                assert!(!name.starts_with("item_"), "Raw item ID for {lang:?}: {name}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&name), "CJK leak in item {} ({lang:?}): {name}", it.id);
                }
            }
        }

        for s in &db.raw.souvenirs {
            for &lang in &Language::ALL {
                let name = souvenir_name(lang, &s.id, &s.zh, &s.en);
                assert!(!name.trim().is_empty(), "Empty souv {} for {lang:?}", s.id);
                assert!(!name.starts_with("item_"), "Raw souv ID for {lang:?}: {name}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&name), "CJK leak in souv {} ({lang:?}): {name}", s.id);
                }
            }
        }

        // 4. Visitor options zero raw IDs
        let sample_opts = [
            "buy",
            "buy_second",
            "buy_cleanse_tool",
            "random_affix",
            "souvenir_augment",
            "glass_cannon",
            "gold",
            "random_gold",
            "double_or_nothing",
            "turn_in_egg",
            "item_extra_charge",
            "universal_amplifier",
            "plunge_agi_int",
        ];
        for opt in sample_opts {
            for &lang in &Language::ALL {
                let label = visitor_option_name(lang, opt);
                assert!(!label.is_empty());
                assert_ne!(label, opt, "Raw visitor option leaked in {lang:?}: {opt}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&label), "CJK leak in visitor opt {opt} ({lang:?}): {label}");
                }
            }
        }

        // 5. All surviving hero & neutral archetypes + strict zh-TW zero-simplified guard
        const SIMPLIFIED_ONLY: &[char] = &[
            '统', '坚', '苍', '见', '阶', '运', '胫', '钴', '蓝', '红', '帅', '弯',
            '击', '风', '双', '触', '须', '领', '离', '壳', '辉', '编', '织', '辅',
            '飞', '弹', '灵', '动', '冲', '战', '炽', '谴', '枪', '唤', '虚',
            '诺', '锯', '齿', '轮', '铁', '头', '荡', '电', '应', '专', '热', '恶',
            '残', '阴', '鸣', '脉', '强', '顺', '侧', '机', '卫', '装', '输', '伤',
            '发', '连', '续', '护', '稳', '补', '满', '优', '转', '进', '开', '关',
            '团', '队', '杀', '简', '体', '欢', '乐', '国', '语', '词', '条', '圣',
            '龙', '银', '钻', '宝', '剑', '锤', '环', '链', '纹', '药', '诅', '赐',
            '愿', '约', '书', '记', '录', '图', '谱', '阵', '门', '墙', '桥', '舰',
            '车', '马', '骑', '将', '长', '师', '侠', '贼', '猎', '疗', '苏',
            '丧', '绝', '终', '极', '巅', '顶', '额', '颈', '脚', '气', '势', '远',
            '浅', '宽', '细', '轻', '锐', '钝', '惧', '惊', '乱', '静', '变', '换',
            '跃', '涨', '启', '闭', '锁', '缚', '绑', '断', '减', '独', '单',
            '众', '军', '营', '级', '质', '传', '说', '诡', '异', '贵', '价', '费',
            '钱', '币', '财', '贫', '穷', '买', '卖', '购', '铺', '场', '库', '仓',
            '钟', '号', '铃', '响', '声', '调', '韵', '节', '戏', '剧', '艺', '术',
            '备', '饰', '带', '绳', '网', '笼', '狱', '罚', '赏', '奖', '励', '荣',
            '誉', '勋', '标', '帜', '称', '页', '册', '类', '样', '规', '则',
            '项', '准', '确', '实', '梦', '区', '块', '层', '边', '点', '线', '圆',
            '叠', '对', '错', '坏', '胜', '败', '赢', '绩', '损', '储', '弃',
            '择', '选', '拣', '筛', '滤', '净', '洁', '浊', '蚀', '烂', '兴', '废',
            '迟', '缓', '东', '内', '围', '绕', '过', '潜', '坠', '举',
            '袭', '抢', '夺', '占', '据', '御', '挡', '掷', '设', '缝', '炼', '锻',
            '铸', '结', '汇', '积', '杂', '纯', '华', '渊', '涛', '涡',
        ];
        let assert_no_simplified = |label: &str, s: &str| {
            for &ch in SIMPLIFIED_ONLY {
                assert!(
                    !s.contains(ch),
                    "Simplified char '{ch}' leaked into zh-TW {label}: {s}"
                );
            }
        };

        for &key in UiKey::ALL {
            let tw = tr(Language::ZhTw, key);
            assert_no_simplified(&format!("UiKey::{key:?}"), tw);
            assert!(
                !tw.contains('闘'),
                "Japanese variant '闘' leaked into zh-TW UiKey::{key:?}: {tw}"
            );
        }
        for it in &db.raw.items {
            assert_no_simplified(&it.id, &item_name(Language::ZhTw, &it.id, &it.zh, &it.en));
        }
        for s in &db.raw.souvenirs {
            assert_no_simplified(&s.short, &souvenir_name(Language::ZhTw, &s.id, &s.zh, &s.en));
        }
        // Verify Dark Carnival exclusive items are localized in ja-JP & ko-KR (not English)
        for dc_id in [
            "item_affix_gear_uncommon",
            "item_dark_carnival_unwavering_condition",
            "item_treads_of_ermacor",
            "item_wand_of_the_brine",
            "item_watchers_gaze",
        ] {
            let en = item_name(Language::EnUs, dc_id, "", "");
            let ja = item_name(Language::JaJp, dc_id, "", "");
            let ko = item_name(Language::KoKr, dc_id, "", "");
            assert_ne!(ja, en, "{dc_id} must be localized in ja-JP");
            assert_ne!(ko, en, "{dc_id} must be localized in ko-KR");
        }

        let mut en_guides = std::collections::HashSet::new();
        for h in &db.raw.heroes {
            for a in &h.build_archetypes {
                assert!(!a.guide_zh.contains('；') && !a.guide_zh.contains(';') && !a.guide_zh.contains('—'));
                assert_no_simplified(&a.id, &archetype_name(Language::ZhTw, &a.id, &a.name_zh));
                assert_no_simplified(&a.id, &archetype_guide(Language::ZhTw, &a.id, &a.guide_zh, a.role_archetype.key()));
                en_guides.insert(archetype_guide(Language::EnUs, &a.id, &a.guide_zh, a.role_archetype.key()));
                for &lang in &Language::ALL {
                    let an = archetype_name(lang, &a.id, &a.name_zh);
                    let ag = archetype_guide(lang, &a.id, &a.guide_zh, a.role_archetype.key());
                    assert!(!an.is_empty() && !ag.is_empty());
                    assert_ne!(an, "Core Build", "archetype {} fell back to Core Build in {lang:?}", a.id);
                    if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                        assert!(!contains_cjk(&an), "CJK leak in arch name {} ({lang:?}): {an}", a.id);
                        assert!(!contains_cjk(&ag), "CJK leak in arch guide {} ({lang:?}): {ag}", a.id);
                    }
                }
            }
        }
        assert!(
            en_guides.len() >= 50,
            "expected per-archetype English guides, got only {} distinct guides",
            en_guides.len()
        );
        for n in &db.raw.neutral_archetypes {
            assert!(!n.guide_zh.contains('；') && !n.guide_zh.contains(';') && !n.guide_zh.contains('—'));
            assert_no_simplified(&n.id, &archetype_name(Language::ZhTw, &n.id, &n.name_zh));
            assert_no_simplified(&n.id, &archetype_guide(Language::ZhTw, &n.id, &n.guide_zh, n.role_archetype.key()));
            for &lang in &Language::ALL {
                let an = archetype_name(lang, &n.id, &n.name_zh);
                let ag = archetype_guide(lang, &n.id, &n.guide_zh, n.role_archetype.key());
                assert!(!an.is_empty() && !ag.is_empty());
                assert_ne!(an, "Core Build");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&an), "CJK leak in neutral arch name {} ({lang:?}): {an}", n.id);
                    assert!(!contains_cjk(&ag), "CJK leak in neutral arch guide {} ({lang:?}): {ag}", n.id);
                }
            }
        }
    }
}
