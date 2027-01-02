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
        self.resolve_with(detect_posix_language())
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

/// Pure-Rust POSIX environment locale detector (used on non-Windows hosts or headless core tests).
/// On Windows, `platform::detect_system_language()` reads `GetUserDefaultUILanguage()` and passes it to `core`.
pub fn detect_posix_language() -> Language {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            let t = val.trim();
            if !t.is_empty() && !t.eq_ignore_ascii_case("c") && !t.eq_ignore_ascii_case("posix") {
                return language_from_bcp47(t);
            }
        }
    }
    Language::EnUs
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
        ["先手", "承伤", "推进", "团战", "打盾", "对线"],
        ["先手", "承傷", "推進", "團戰", "打盾", "對線"],
        ["Initiation", "Frontline", "Push", "Teamfight", "DPS / Roshan", "Laning"],
        ["Инициация", "Стойкость", "Пуш", "Тимфайт", "Рошан", "Лайнинг"],
        ["イニシエート", "耐久", "プッシュ", "集団戦", "ロシャン", "レーン"],
        ["이니시", "내구력", "푸시", "한타", "로샨", "라인전"],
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
    AboutApp,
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
    SwitchHintPrefix,
    HeroRecsTitle,
    EmptyStarBanner,
    KitsSectionTitle,
    LockedCountPrefix,
    StarWholeKit,
    UnstarWholeKit,
    FlexDrawerLabel,
    AltRecipe,
    OtherPoolTitle,
    CatPhysical,
    CatMagic,
    CatFrontline,
    CatSupport,
    CatUtility,
    // Mode 2 Overlay pills
    OverlayEmptyStar,
    OverlaySkillUp,
    OverlayReroll,
    OverlaySkipReward,
    OverlayVisitorCustody,
    // Update messages
    UpdateAlreadyNewer,
    UpdateDownloadFailed,
    UpdateVerifyFailed,
    UpdateInstallingRestart,
    UpdateErrNetworkTimeout,
    UpdateErrServiceUnavailable,
    UpdateErrLocateDir,
    UpdateErrSwapFailed,
    UpdateErrLaunchFailed,
    // Status & sync pills
    StatusRefreshing,
    StatusUpdated,
    StatusOfflinePack,
    StatusWaitingGsi,
    StatusGsiLive,
    StatusVisionLive,
    StatusSpectator,
    StatusUpdateFound,
    StatusModelMissing,
    // Mode 1 Draft BP UI
    DraftModeAp,
    DraftModeCm,
    DraftAutoRole,
    DraftComfortOnly,
    DraftSearchHint,
    DraftGsiOptPrefix,
    DraftCopyBtn,
    DraftCopiedBtn,
    DraftBansLabel,
    DraftNoMatches,
    DraftStepPrefix,
    DraftPickAction,
    DraftBanAction,
    DraftGapInitiation,
    DraftGapFrontline,
    DraftGapPhysical,
    DraftGapBurst,
    DraftGapPush,
    DraftGapSupport,
    DraftGapCore,
    DraftBalanceWaiting,
    DraftBalanceEven,
    DraftBalanceRadMatchups,
    DraftBalanceRadSynergy,
    DraftBalanceRadOverall,
    DraftBalanceDireMatchups,
    DraftBalanceDireSynergy,
    DraftBalanceDireOverall,
    DraftReasonCounters,
    DraftReasonSynergy,
    DraftReasonDenies,
    DraftReasonHighMetaWr,
    DraftReasonThreat,
    DraftReasonStrongMeta,
    // Mode 2 Midway UI & Core Augment Micro-Strip
    MidwaySearchHeroHint,
    MidwayBackToPicks,
    MidwayBaseItemHint,
    MidwayOwnedTag,
    MidwayNoKitsHint,
    MidwayRecipeScroll,
    MidwayTeammateHasAura,
    MidwayAllyAuraBtn,
    MidwayAuraSwappedPrefix,
    MidwayAuraUndoBtn,
    MidwayAuraSwappedOrig,
    MidwayArchSelectHero,
    MidwayArchBestSingleWr,
    MidwayArchBestHighDiffWr,
    MidwayArchTeamFrontline,
    MidwayArchTeamPhysical,
    MidwayArchTeamMagic,
    MidwayArchTeamHeal,
    MidwayArchSouvFitPrefix,
    MidwayArchFillTeamPrefix,
    MidwayHeroPickGapFront,
    MidwayHeroPickGapRphys,
    MidwayHeroPickGapMagic,
    MidwayHeroPickGapHeal,
    MidwayHeroPickStrongSynergy,
    MidwayHeroPickWithAllySynergy,
    MidwayHeroPickRoleFront,
    MidwayHeroPickRoleHeal,
    MidwayHeroPickRoleMagic,
    MidwayHeroPickRoleRphys,
    MidwaySecAugments,
    MidwaySecSkillRoute,
    MidwaySecSouvenirs,
    MidwayRarityCommon,
    MidwayRarityUncommon,
    MidwayRarityRare,
    MidwayRarityLegendary,
    MidwayAugActiveSlot,
    MidwayAugAnySlot,
    MidwayAugBestPrefix,
    MidwaySkillCustomTag,
    MidwaySkillFirst3Prefix,
    MidwaySkillRank1,
    MidwaySkillRank2,
    MidwaySkillRank3,
    MidwaySkillRank4,
    MidwaySkillUltTag,
    MidwaySouvOwnedCountPrefix,
    MidwaySouvNeutralArchTag,
    MidwayGoldBuyable,
    MidwayGoldRemaining,
    MidwayAntiqueDropHint,
    MidwayStarItemBtn,
    MidwayStarredItemBtn,
    MidwayRecipeBackParent,
    MidwaySwitchBtn,
    OverlayCloseFirstSuffix,
    OverlayStarredAug,
    OverlayDataDiffPrefix,
    OverlayVisitorDuplicateTop,
    OverlayVisitorDuplicateAlt,
    OverlayVisitorTuneTop,
    OverlayVisitorScrapTop,
    OverlayVisitorGiveTop,
    OverlayVisitorLeave,
    // About modal details
    AboutAuthorLabel,
    AboutReleaseNotes,
    AboutNoNotes,
    DraftClearPicks,
    MidwayMoreBuilds,
    MidwayExpandMoreRecAugments,
    MidwayExpandAllAugments,
    MidwayCollapseList,
    MidwayExpandAllSouvenirs,
    MidwayModeKit,
    MidwayModeCustom,
    MidwayCustomSelectedCount,
    MidwayCustomItemsEmptyHint,
    MidwayCustomAugsEmptyHint,
    MidwayImportKit,
    MidwayClearCustom,
    MidwaySkillBaked10Prefix,
    AboutAcknowledgmentsTitle,
    AboutOpenSourceHeading,
    AboutPublicDataHeading,
    AboutValveDisclaimer,
    AboutFeedbackLabel,
    VisitorHeldPrefix,
}

impl UiKey {
    pub const ALL: &'static [UiKey] = &[
        UiKey::ModeBp,
        UiKey::ModeMidway,
        UiKey::ClickThrough,
        UiKey::PinTop,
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
        UiKey::AboutApp,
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
        UiKey::SwitchHintPrefix,
        UiKey::HeroRecsTitle,
        UiKey::EmptyStarBanner,
        UiKey::KitsSectionTitle,
        UiKey::LockedCountPrefix,
        UiKey::StarWholeKit,
        UiKey::UnstarWholeKit,
        UiKey::FlexDrawerLabel,
        UiKey::AltRecipe,
        UiKey::OtherPoolTitle,
        UiKey::CatPhysical,
        UiKey::CatMagic,
        UiKey::CatFrontline,
        UiKey::CatSupport,
        UiKey::CatUtility,
        UiKey::OverlayEmptyStar,
        UiKey::OverlaySkillUp,
        UiKey::OverlayReroll,
        UiKey::OverlaySkipReward,
        UiKey::OverlayVisitorCustody,
        UiKey::UpdateAlreadyNewer,
        UiKey::UpdateDownloadFailed,
        UiKey::UpdateVerifyFailed,
        UiKey::UpdateInstallingRestart,
        UiKey::UpdateErrNetworkTimeout,
        UiKey::UpdateErrServiceUnavailable,
        UiKey::UpdateErrLocateDir,
        UiKey::UpdateErrSwapFailed,
        UiKey::UpdateErrLaunchFailed,
        UiKey::StatusRefreshing,
        UiKey::StatusUpdated,
        UiKey::StatusOfflinePack,
        UiKey::StatusWaitingGsi,
        UiKey::StatusGsiLive,
        UiKey::StatusVisionLive,
        UiKey::StatusSpectator,
        UiKey::StatusUpdateFound,
        UiKey::StatusModelMissing,
        UiKey::DraftModeAp,
        UiKey::DraftModeCm,
        UiKey::DraftAutoRole,
        UiKey::DraftComfortOnly,
        UiKey::DraftSearchHint,
        UiKey::DraftGsiOptPrefix,
        UiKey::DraftCopyBtn,
        UiKey::DraftCopiedBtn,
        UiKey::DraftBansLabel,
        UiKey::DraftNoMatches,
        UiKey::DraftStepPrefix,
        UiKey::DraftPickAction,
        UiKey::DraftBanAction,
        UiKey::DraftGapInitiation,
        UiKey::DraftGapFrontline,
        UiKey::DraftGapPhysical,
        UiKey::DraftGapBurst,
        UiKey::DraftGapPush,
        UiKey::DraftGapSupport,
        UiKey::DraftGapCore,
        UiKey::DraftBalanceWaiting,
        UiKey::DraftBalanceEven,
        UiKey::DraftBalanceRadMatchups,
        UiKey::DraftBalanceRadSynergy,
        UiKey::DraftBalanceRadOverall,
        UiKey::DraftBalanceDireMatchups,
        UiKey::DraftBalanceDireSynergy,
        UiKey::DraftBalanceDireOverall,
        UiKey::DraftReasonCounters,
        UiKey::DraftReasonSynergy,
        UiKey::DraftReasonDenies,
        UiKey::DraftReasonHighMetaWr,
        UiKey::DraftReasonThreat,
        UiKey::DraftReasonStrongMeta,
        UiKey::MidwaySearchHeroHint,
        UiKey::MidwayBackToPicks,
        UiKey::MidwayBaseItemHint,
        UiKey::MidwayOwnedTag,
        UiKey::MidwayNoKitsHint,
        UiKey::MidwayRecipeScroll,
        UiKey::MidwayTeammateHasAura,
        UiKey::MidwayAllyAuraBtn,
        UiKey::MidwayAuraSwappedPrefix,
        UiKey::MidwayAuraUndoBtn,
        UiKey::MidwayAuraSwappedOrig,
        UiKey::MidwayArchSelectHero,
        UiKey::MidwayArchBestSingleWr,
        UiKey::MidwayArchBestHighDiffWr,
        UiKey::MidwayArchTeamFrontline,
        UiKey::MidwayArchTeamPhysical,
        UiKey::MidwayArchTeamMagic,
        UiKey::MidwayArchTeamHeal,
        UiKey::MidwayArchSouvFitPrefix,
        UiKey::MidwayArchFillTeamPrefix,
        UiKey::MidwayHeroPickGapFront,
        UiKey::MidwayHeroPickGapRphys,
        UiKey::MidwayHeroPickGapMagic,
        UiKey::MidwayHeroPickGapHeal,
        UiKey::MidwayHeroPickStrongSynergy,
        UiKey::MidwayHeroPickWithAllySynergy,
        UiKey::MidwayHeroPickRoleFront,
        UiKey::MidwayHeroPickRoleHeal,
        UiKey::MidwayHeroPickRoleMagic,
        UiKey::MidwayHeroPickRoleRphys,
        UiKey::MidwaySecAugments,
        UiKey::MidwaySecSkillRoute,
        UiKey::MidwaySecSouvenirs,
        UiKey::MidwayRarityCommon,
        UiKey::MidwayRarityUncommon,
        UiKey::MidwayRarityRare,
        UiKey::MidwayRarityLegendary,
        UiKey::MidwayAugActiveSlot,
        UiKey::MidwayAugAnySlot,
        UiKey::MidwayAugBestPrefix,
        UiKey::MidwaySkillCustomTag,
        UiKey::MidwaySkillFirst3Prefix,
        UiKey::MidwaySkillRank1,
        UiKey::MidwaySkillRank2,
        UiKey::MidwaySkillRank3,
        UiKey::MidwaySkillRank4,
        UiKey::MidwaySkillUltTag,
        UiKey::MidwaySouvOwnedCountPrefix,
        UiKey::MidwaySouvNeutralArchTag,
        UiKey::MidwayGoldBuyable,
        UiKey::MidwayGoldRemaining,
        UiKey::MidwayAntiqueDropHint,
        UiKey::MidwayStarItemBtn,
        UiKey::MidwayStarredItemBtn,
        UiKey::MidwayRecipeBackParent,
        UiKey::MidwaySwitchBtn,
        UiKey::OverlayCloseFirstSuffix,
        UiKey::OverlayStarredAug,
        UiKey::OverlayDataDiffPrefix,
        UiKey::OverlayVisitorDuplicateTop,
        UiKey::OverlayVisitorDuplicateAlt,
        UiKey::OverlayVisitorTuneTop,
        UiKey::OverlayVisitorScrapTop,
        UiKey::OverlayVisitorGiveTop,
        UiKey::OverlayVisitorLeave,
        UiKey::AboutAuthorLabel,
        UiKey::AboutReleaseNotes,
        UiKey::AboutNoNotes,
        UiKey::DraftClearPicks,
        UiKey::MidwayMoreBuilds,
        UiKey::MidwayExpandMoreRecAugments,
        UiKey::MidwayExpandAllAugments,
        UiKey::MidwayCollapseList,
        UiKey::MidwayExpandAllSouvenirs,
        UiKey::MidwayModeKit,
        UiKey::MidwayModeCustom,
        UiKey::MidwayCustomSelectedCount,
        UiKey::MidwayCustomItemsEmptyHint,
        UiKey::MidwayCustomAugsEmptyHint,
        UiKey::MidwayImportKit,
        UiKey::MidwayClearCustom,
        UiKey::MidwaySkillBaked10Prefix,
        UiKey::AboutAcknowledgmentsTitle,
        UiKey::AboutOpenSourceHeading,
        UiKey::AboutPublicDataHeading,
        UiKey::AboutValveDisclaimer,
        UiKey::AboutFeedbackLabel,
        UiKey::VisitorHeldPrefix,
    ];
}

/// Format the version-explicit update button label across all 10 languages
/// (e.g. `更新到 v0.7.2` / `Update to v0.7.2`). Never uses legacy "重启更新" / "Restart to Update"
/// or ambiguous "立即更新" / "Update Now" phrasing.
pub fn format_update_to_version(lang: Language, version: &str) -> String {
    match lang {
        Language::ZhCn => format!("更新到 v{version}"),
        Language::ZhTw => format!("更新至 v{version}"),
        Language::EnUs => format!("Update to v{version}"),
        Language::RuRu => format!("Обновить до v{version}"),
        Language::JaJp => format!("v{version} に更新"),
        Language::KoKr => format!("v{version} 업데이트"),
        Language::DeDe => format!("Auf v{version} updaten"),
        Language::FrFr => format!("Passer à v{version}"),
        Language::EsEs => format!("Actualizar a v{version}"),
        Language::PtBr => format!("Atualizar para v{version}"),
    }
}

pub fn tr(lang: Language, key: UiKey) -> &'static str {
    let row: [&'static str; 10] = match key {
        UiKey::ModeBp => [
            "BP", "BP", "Draft", "Драфт", "ドラフト",
            "밴픽", "Draft", "Draft", "Draft", "Draft",
        ],
        UiKey::ModeMidway => [
            "迷乱", "迷亂", "Midway", "Ярмарка", "迷乱",
            "미드웨이", "Midway", "Midway", "Midway", "Midway",
        ],
        UiKey::ClickThrough => [
            "穿透", "穿透", "Click-Thru", "Сквозь", "透過",
            "투과", "Durchklick", "Traverser", "Traspasar", "Atravessar",
        ],
        UiKey::PinTop => [
            "置顶", "置頂", "Pin", "Поверх", "固定",
            "고정", "Oben", "Épingler", "Fijar", "Fixar",
        ],
        UiKey::SyncingModels => [
            "准备画面识别", "準備畫面辨識", "Preparing Vision", "Подготовка зрения", "画面認識を準備中",
            "화면 인식 준비 중", "Erkennung lädt", "Préparation visuelle", "Preparando visión", "Preparando visão",
        ],
        UiKey::OpacityLabel => [
            "透明度", "透明度", "Opacity", "Прозрачность", "不透明度",
            "투명도", "Deckkraft", "Opacité", "Opacidad", "Opacidade",
        ],
        UiKey::OpacityStandard => [
            "标准", "標準", "Solid", "Плотно", "標準",
            "표준", "Solid", "Opaque", "Sólido", "Sólido",
        ],
        UiKey::OpacityLightGlass => [
            "轻透", "輕透", "Glass", "Стекло", "半透明",
            "반투명", "Glas", "Verre", "Vidrio", "Vidro",
        ],
        UiKey::OpacityTranslucent => [
            "通透", "通透", "Clear", "Лёгкий", "透過",
            "투명", "Klar", "Clair", "Claro", "Claro",
        ],
        UiKey::LanguageLabel => [
            "语言", "語言", "Language", "Язык", "言語",
            "언어", "Sprache", "Langue", "Idioma", "Idioma",
        ],
        UiKey::LanguageFollowSystem => [
            "跟随系统", "跟隨系統", "Follow System", "Как в системе", "システムに従う",
            "시스템 언어", "Systemsprache", "Langue du système", "Seguir sistema", "Seguir sistema",
        ],
        UiKey::CombatAutoCollapse => [
            "战斗自动收起", "戰鬥自動收起", "Auto-collapse in combat", "Сворачивать в бою", "戦闘時に自動収納",
            "전투 시 자동 접기", "Im Kampf einklappen", "Réduire en combat", "Ocultar en combate", "Recolher em combate",
        ],
        UiKey::ResetPanel => [
            "重置本局视图", "重設本局視圖", "Reset Match View", "Сбросить вид матча", "表示をリセット",
            "현재 화면 초기화", "Ansicht zurücksetzen", "Réinitialiser la vue", "Restablecer vista", "Redefinir visão",
        ],
        UiKey::RefreshMeta => [
            "刷新胜率数据", "更新勝率資料", "Refresh Winrate Data", "Обновить статистику", "勝率データを更新",
            "승률 데이터 새로고침", "Siegraten aktualisieren", "Actualiser les données", "Actualizar estadísticas", "Atualizar estatísticas",
        ],
        UiKey::CheckUpdates => [
            "检查更新", "檢查更新", "Check Updates", "Проверить обновления", "更新を確認",
            "업데이트 확인", "Nach Updates suchen", "Vérifier les mises à jour", "Buscar actualizaciones", "Verificar atualizações",
        ],
        UiKey::CheckingUpdates => [
            "检查更新中", "檢查更新中", "Checking", "Проверка", "確認中",
            "확인 중", "Prüfe", "Vérification", "Buscando", "Verificando",
        ],
        UiKey::DownloadingUpdate => [
            "下载更新中", "下載更新中", "Downloading", "Загрузка", "ダウンロード中",
            "다운로드 중", "Lädt herunter", "Téléchargement", "Descargando", "Baixando",
        ],
        UiKey::InstallingUpdate => [
            "正在更新", "正在更新", "Installing", "Установка", "更新中",
            "설치 중", "Installiere", "Installation", "Instalando", "Instalando",
        ],
        UiKey::AboutApp => [
            "关于 DBT", "關於 DBT", "About DBT", "О DBT", "DBT について",
            "DBT 정보", "Über DBT", "À propos de DBT", "Acerca de DBT", "Sobre o DBT",
        ],
        UiKey::AboutSubtitle => [
            "开源 Dota 2 选人与迷乱奇境助手", "開源 Dota 2 選角與迷亂奇境助手", "Open-source Dota 2 Draft & Midway of Madness Assistant", "Открытый помощник для драфта и «Ярмарки безумия» в Dota 2", "オープンソース Dota 2 ドラフト＆迷乱アシスタント",
            "오픈소스 Dota 2 밴픽 및 미드웨이 도우미", "Open-Source-Assistent für Dota 2 Draft & Midway of Madness", "Assistant open-source Dota 2 pour Draft et Midway of Madness", "Asistente open-source de Draft y Midway of Madness para Dota 2", "Assistente open-source de Draft e Midway of Madness para Dota 2",
        ],
        UiKey::AboutVersion => [
            "版本", "版本", "Version", "Версия", "バージョン",
            "버전", "Version", "Version", "Versión", "Versão",
        ],
        UiKey::AboutLicense => [
            "开源协议", "開源協議", "License", "Лицензия", "ライセンス",
            "라이선스", "Lizenz", "Licence", "Licencia", "Licença",
        ],
        UiKey::AboutClose => [
            "关闭", "關閉", "Close", "Закрыть", "閉じる",
            "닫기", "Schließen", "Fermer", "Cerrar", "Fechar",
        ],
        UiKey::AboutOpenGithub => [
            "打开 GitHub", "開啟 GitHub", "Open GitHub", "Открыть GitHub", "GitHub を開く",
            "GitHub 열기", "GitHub öffnen", "Ouvrir GitHub", "Abrir GitHub", "Abrir GitHub",
        ],
        UiKey::AboutUpToDate => [
            "已是最新版本", "已是最新版本", "Up to date", "Актуальная версия", "最新バージョンです",
            "최신 버전입니다", "Aktuell", "À jour", "Actualizado", "Atualizado",
        ],
        UiKey::SideRadiant => [
            "天辉", "天輝", "Radiant", "Силы Света", "ラディアント",
            "래디언트", "Radiant", "Radiant", "Radiant", "Iluminados",
        ],
        UiKey::SideDire => [
            "夜魇", "夜魘", "Dire", "Силы Тьмы", "ダイア",
            "다이어", "Dire", "Dire", "Dire", "Temidos",
        ],
        UiKey::ResetShort => [
            "重置", "重設", "Reset", "Сброс", "リセット",
            "초기화", "Reset", "Reset", "Reset", "Reset",
        ],
        UiKey::PickRecs => [
            "优选英雄", "優選英雄", "Top Picks", "Лучшие пики", "有力ピック",
            "유력 픽", "Top-Picks", "Meilleurs picks", "Mejores picks", "Melhores picks",
        ],
        UiKey::BanRecs => [
            "优先禁用", "優先禁用", "Top Bans", "Лучшие баны", "優先バン",
            "우선 밴", "Top-Bans", "Meilleurs bans", "Mejores bans", "Melhores bans",
        ],
        UiKey::DraftBalance => [
            "阵容胜率", "陣容勝率", "Win Odds", "Шансы победы", "勝率予想",
            "조합 승률", "Siegchance", "Chances de victoire", "Ventaja de victoria", "Chance de vitória",
        ],
        UiKey::SwitchHintPrefix => [
            "可转流派", "可轉流派", "Pivot to", "Сменить на", "切替候補",
            "전환 후보", "Wechsel zu", "Basculer vers", "Cambiar a", "Mudar para",
        ],
        UiKey::HeroRecsTitle => [
            "英雄选择", "英雄選擇", "Hero Picks", "Выбор героя", "ヒーロー選択",
            "영웅 선택", "Heldenwahl", "Choix héros", "Selección de héroe", "Seleção de herói",
        ],
        UiKey::EmptyStarBanner => [
            "点击 ☆ 收藏本局追踪装备", "點擊 ☆ 收藏本局追蹤裝備", "Click ☆ to star target items", "Нажмите ☆ для отслеживания предметов", "☆ を押して目標装備をお気に入り登録",
            "☆ 를 눌러 목표 아이템 즐겨찾기", "☆ klicken, um Zielgegenstände zu merken", "Cliquez sur ☆ pour suivre des objets", "Pulsa ☆ para seguir objetos objetivo", "Clique em ☆ para acompanhar itens",
        ],
        UiKey::KitsSectionTitle => [
            "出装方案", "出裝方案", "Builds", "Сборки", "ビルド",
            "아이템 빌드", "Builds", "Builds", "Builds", "Builds",
        ],
        UiKey::LockedCountPrefix => [
            "已收藏 ", "已收藏 ", "Starred ", "Избранное ", "登録数 ",
            "즐겨찾기 ", "Gemerkt ", "Suivis ", "Marcados ", "Favoritos ",
        ],
        UiKey::StarWholeKit => [
            "☆ 收藏整套", "☆ 收藏整套", "☆ Star Build", "☆ В избранное", "☆ セット登録",
            "☆ 세트 등록", "☆ Build merken", "☆ Suivre build", "☆ Seguir set", "☆ Favoritar",
        ],
        UiKey::UnstarWholeKit => [
            "★ 已藏整套", "★ 已藏整套", "★ Starred", "★ В избранном", "★ 登録済み",
            "★ 세트 등록됨", "★ Gemerkt", "★ Suivi", "★ Seguido", "★ Favoritado",
        ],
        UiKey::FlexDrawerLabel => [
            "可选替换", "可選替換", "Alternatives", "Замены", "代替候補",
            "대체 아이템", "Alternativen", "Alternatives", "Alternativas", "Alternativas",
        ],
        UiKey::AltRecipe => [
            "其他配方", "其他配方", "Alt Recipe", "Другой рецепт", "別レシピ",
            "다른 조합법", "Anderes Rezept", "Autre recette", "Otra receta", "Outra receita",
        ],
        UiKey::OtherPoolTitle => [
            "全部可选装备", "全部可選裝備", "All Items", "Все предметы", "全装備一覧",
            "전체 아이템", "Alle Gegenstände", "Tous les objets", "Todos los objetos", "Todos os itens",
        ],
        UiKey::CatPhysical => [
            "物理", "物理", "Physical", "Физический", "物理",
            "물리", "Physisch", "Physique", "Físico", "Físico",
        ],
        UiKey::CatMagic => [
            "魔法", "魔法", "Magic", "Магия", "魔法",
            "마법", "Magie", "Magie", "Magia", "Magia",
        ],
        UiKey::CatFrontline => [
            "承伤", "承傷", "Durability", "Стойкость", "耐久",
            "내구력", "Abwehr", "Résistance", "Resistencia", "Resistência",
        ],
        UiKey::CatSupport => [
            "辅助", "輔助", "Support", "Поддержка", "サポート",
            "보조", "Support", "Soutien", "Apoyo", "Suporte",
        ],
        UiKey::CatUtility => [
            "功能", "功能", "Utility", "Особые", "機能",
            "유틸리티", "Nutzen", "Utilitaire", "Utilidad", "Utilidade",
        ],
        UiKey::OverlayEmptyStar => [
            "请先在面板收藏出装方案或目标单件", "請先在面板收藏出裝方案或目標單件", "Star a build or target items in the panel", "Выберите сборку или отметьте предметы в панели", "パネルでビルドまたは目標装備を登録してください",
            "패널에서 빌드나 목표 아이템을 선택하세요", "Build oder Zielgegenstände im Panel auswählen", "Sélectionnez un build ou des objets cibles dans le panneau", "Selecciona un build o marca objetos en el panel", "Selecione uma build ou marque itens no painel",
        ],
        UiKey::OverlaySkillUp => [
            "↑ 加点", "↑ 加點", "↑ Skill", "↑ Скилл", "↑ スキル",
            "↑ 스킬", "↑ Skill", "↑ Sort", "↑ Skill", "↑ Skill",
        ],
        UiKey::OverlayReroll => [
            "刷新", "刷新", "Reroll", "Обновить", "リロール",
            "새로고침", "Neu würfeln", "Relancer", "Renovar", "Atualizar",
        ],
        UiKey::OverlaySkipReward => [
            "建议跳过", "建議跳過", "Skip Offer", "Пропустить", "スキップ推奨",
            "건너뛰기 권장", "Überspringen", "Passer", "Omitir", "Pular",
        ],
        UiKey::OverlayVisitorCustody => [
            "访客寄存", "訪客寄存", "Visitor Custody", "У гостя", "訪問者預かり",
            "방문자 보관", "Gast-Verwahrung", "Garde visiteur", "Custodia visitante", "Guarda visitante",
        ],
        UiKey::UpdateAlreadyNewer => [
            "当前已是更高版本", "目前已是更高版本", "Already on a newer version", "Уже установлена новее", "すでに新しいバージョンです",
            "이미 더 최신 버전입니다", "Bereits neuere Version", "Version plus récente", "Ya tienes una versión más nueva", "Já está em versão mais nova",
        ],
        UiKey::UpdateDownloadFailed => [
            "下载失败，请检查网络后重试", "下載失敗，請檢查網路後重試", "Download failed, check network", "Ошибка загрузки, проверьте сеть", "ダウンロード失敗、通信を確認",
            "다운로드 실패, 네트워크 확인", "Download fehlgeschlagen", "Échec du téléchargement", "Error de descarga", "Falha no download",
        ],
        UiKey::UpdateVerifyFailed => [
            "更新校验未通过，已自动取消", "更新校驗未通過，已自動取消", "Update verification failed", "Проверка обновления не пройдена", "更新の検証に失敗しました",
            "업데이트 검증 실패", "Update-Prüfung fehlgeschlagen", "Échec de vérification", "Verificación fallida", "Falha na verificação",
        ],
        UiKey::UpdateInstallingRestart => [
            "正在替换并重启", "正在替換並重新啟動", "Installing and restarting", "Установка и перезапуск", "適用して再起動中",
            "설치 및 재시작 중", "Installiere und starte neu", "Installation et redémarrage", "Instalando y reiniciando", "Instalando e reiniciando",
        ],
        UiKey::UpdateErrNetworkTimeout => [
            "网络连接超时，请稍后重试", "網路連線逾時，請稍後重試", "Network timeout, please retry", "Тайм-аут сети, повторите позже", "通信がタイムアウトしました",
            "네트워크 시간 초과, 다시 시도하세요", "Zeitüberschreitung, bitte wiederholen", "Délai réseau dépassé, réessayez", "Tiempo de red agotado, reintenta", "Tempo de rede esgotado, tente novamente",
        ],
        UiKey::UpdateErrServiceUnavailable => [
            "更新服务暂不可用，请稍后重试", "更新服務暫不可用，請稍後重試", "Update service unavailable", "Сервис обновлений недоступен", "更新サービスが一時利用不可です",
            "업데이트 서비스를 이용할 수 없습니다", "Update-Dienst nicht verfügbar", "Service de mise à jour indisponible", "Servicio de actualización no disponible", "Serviço de atualização indisponível",
        ],
        UiKey::UpdateErrLocateDir => [
            "无法定位程序目录，请稍后重试", "無法定位程式目錄，請稍後重試", "Cannot locate app directory", "Не удалось найти папку программы", "アプリフォルダを特定できません",
            "앱 폴더를 찾을 수 없습니다", "App-Ordner nicht gefunden", "Dossier de l'application introuvable", "No se encuentra la carpeta", "Não foi possível localizar a pasta",
        ],
        UiKey::UpdateErrSwapFailed => [
            "更新替换失败，已保留当前版本", "更新替換失敗，已保留目前版本", "Update swap failed, kept current version", "Ошибка замены, сохранена текущая версия", "更新の置換に失敗しました",
            "업데이트 교체 실패, 기존 버전 유지", "Update fehlgeschlagen, alte Version behalten", "Échec du remplacement, version conservée", "Fallo al reemplazar, versión conservada", "Falha ao substituir, versão mantida",
        ],
        UiKey::UpdateErrLaunchFailed => [
            "启动新版本失败，已恢复当前版本", "啟動新版本失敗，已恢復目前版本", "Failed to launch new version, restored previous", "Не удалось запустить новую версию", "新バージョンの起動に失敗しました",
            "새 버전 실행 실패, 이전 버전 복구", "Start fehlgeschlagen, alte Version wiederhergestellt", "Échec du lancement, version restaurée", "Error al iniciar, versión restaurada", "Falha ao iniciar, versão restaurada",
        ],
        UiKey::StatusRefreshing => [
            "刷新中...", "重新整理中...", "Refreshing...", "Обновление...", "更新中...",
            "새로고침 중...", "Aktualisiere...", "Actualisation...", "Actualizando...", "Atualizando...",
        ],
        UiKey::StatusUpdated => [
            "已更新", "已更新", "Updated", "Обновлено", "更新済",
            "업데이트됨", "Aktualisiert", "À jour", "Actualizado", "Atualizado",
        ],
        UiKey::StatusOfflinePack => [
            "离线数据", "離線資料", "Offline Data", "Офлайн-данные", "オフラインデータ",
            "오프라인 데이터", "Offline-Daten", "Données hors ligne", "Datos sin conexión", "Dados offline",
        ],
        UiKey::StatusWaitingGsi => [
            "未连接游戏", "未連接遊戲", "Game Not Connected", "Игра не подключена", "ゲーム未接続",
            "게임 미연결", "Spiel nicht verbunden", "Jeu non connecté", "Juego no conectado", "Jogo não conectado",
        ],
        UiKey::StatusGsiLive => [
            "已连接游戏", "已連接遊戲", "Game Connected", "Игра подключена", "ゲーム接続中",
            "게임 연결됨", "Spiel verbunden", "Jeu connecté", "Juego conectado", "Jogo conectado",
        ],
        UiKey::StatusVisionLive => [
            "对局实时同步", "對局即時同步", "Live Match Sync", "Синхронизация матча", "対局リアルタイム同期",
            "실시간 매치 동기화", "Echtzeit-Sync", "Synchro en direct", "Sincronización en vivo", "Sincronização ao vivo",
        ],
        UiKey::StatusSpectator => [
            "观战实时同步", "觀戰即時同步", "Spectator Sync", "Режим зрителя", "観戦同期中",
            "관전 동기화", "Zuschauer-Sync", "Synchro spectateur", "Modo espectador", "Modo espectador",
        ],
        UiKey::StatusUpdateFound => [
            "发现新版本", "發現新版本", "Update available", "Доступно обновление", "新バージョンあり",
            "새 버전 있음", "Update verfügbar", "Mise à jour dispo", "Actualización lista", "Atualização pronta",
        ],
        UiKey::StatusModelMissing => [
            "缺少识别组件", "缺少辨識組件", "Vision Pack Missing", "Нет модуля зрения", "認識データ未取得",
            "인식 모듈 없음", "Erkennungspaket fehlt", "Module visuel manquant", "Falta módulo visual", "Falta módulo visual",
        ],
        UiKey::DraftModeAp => [
            "全英雄选择", "全英雄選擇", "All Pick", "All Pick", "オールピック",
            "올 픽", "All Pick", "All Pick", "All Pick", "All Pick",
        ],
        UiKey::DraftModeCm => [
            "队长模式", "隊長模式", "Captains Mode", "Captains Mode", "キャプテンモード",
            "캡틴 모드", "Captains Mode", "Mode Capitaines", "Modo Capitanes", "Modo Capitães",
        ],
        UiKey::DraftAutoRole => [
            "自动", "自動", "Auto", "Авто", "自動",
            "자동", "Auto", "Auto", "Auto", "Auto",
        ],
        UiKey::DraftComfortOnly => [
            "常用", "常用", "Favorites", "Избранные", "得意",
            "선호", "Favoriten", "Favoris", "Favoritos", "Favoritos",
        ],
        UiKey::DraftSearchHint => [
            "输入英雄名或拼音简称...", "輸入英雄名或拼音簡稱...", "Search hero name or alias...", "Поиск героя по имени...", "ヒーロー名を検索...",
            "영웅 이름 검색...", "Helden suchen...", "Rechercher un héros...", "Buscar héroe...", "Buscar herói...",
        ],
        UiKey::DraftGsiOptPrefix => [
            "Dota 2 启动参数", "Dota 2 啟動參數", "Dota 2 launch option", "Параметр запуска Dota 2", "Dota 2 起動オプション",
            "Dota 2 실행 옵션", "Dota 2 Startoption", "Option de lancement Dota 2", "Opción de inicio de Dota 2", "Opção de inicialização do Dota 2",
        ],
        UiKey::DraftCopyBtn => [
            "复制", "複製", "Copy", "Копировать", "コピー",
            "복사", "Kopieren", "Copier", "Copiar", "Copiar",
        ],
        UiKey::DraftCopiedBtn => [
            "已复制", "已複製", "Copied", "Скопировано", "コピー済み",
            "복사됨", "Kopiert", "Copié", "Copiado", "Copiado",
        ],
        UiKey::DraftBansLabel => [
            "禁用", "禁用", "Bans", "Баны", "バン",
            "밴", "Bans", "Bans", "Bans", "Bans",
        ],
        UiKey::DraftNoMatches => [
            "无匹配英雄", "無符合英雄", "No matching heroes", "Герои не найдены", "該当ヒーローなし",
            "일치하는 영웅 없음", "Keine Treffer", "Aucun résultat", "Sin resultados", "Sem resultados",
        ],
        UiKey::DraftStepPrefix => [
            "顺位", "順位", "Step", "Шаг", "手番",
            "순서", "Zug", "Tour", "Turno", "Turno",
        ],
        UiKey::DraftPickAction => [
            "选人", "選角", "Pick", "Пик", "ピック",
            "픽", "Pick", "Pick", "Pick", "Pick",
        ],
        UiKey::DraftBanAction => [
            "禁用", "禁用", "Ban", "Бан", "バン",
            "밴", "Ban", "Ban", "Ban", "Ban",
        ],
        UiKey::DraftGapInitiation => [
            "缺少先手控制", "缺少先手控制", "Needs Initiation", "Нужна инициация", "先手制御不足",
            "이니시 부족", "Braucht Initiation", "Manque d'initiation", "Falta iniciación", "Falta iniciação",
        ],
        UiKey::DraftGapFrontline => [
            "缺少承伤英雄", "缺少承傷英雄", "Needs Durability", "Нужна стойкость", "耐久役不足",
            "내구력 부족", "Braucht Widerstandskraft", "Manque de résistance", "Falta resistencia", "Falta resistência",
        ],
        UiKey::DraftGapPhysical => [
            "缺少物理输出", "缺少物理輸出", "Needs Physical DPS", "Нужен физический урон", "物理火力不足",
            "물리 딜러 부족", "Braucht physischen Schaden", "Manque de dégâts physiques", "Falta daño físico", "Falta dano físico",
        ],
        UiKey::DraftGapBurst => [
            "缺少法术爆发", "缺少法術爆發", "Needs Magic Burst", "Нужен магический взрыв", "魔法バースト不足",
            "마법 폭딜 부족", "Braucht Magie-Burst", "Manque de burst magique", "Falta daño explosivo", "Falta dano mágico",
        ],
        UiKey::DraftGapPush => [
            "缺少推进能力", "缺少推進能力", "Needs Push", "Нужен пуш", "プッシュ力不足",
            "푸시력 부족", "Braucht Push", "Manque de push", "Falta empuje", "Falta avanço",
        ],
        UiKey::DraftGapSupport => [
            "缺少支援辅助", "缺少支援輔助", "Needs Support", "Нужен саппорт", "サポート不足",
            "서포터 부족", "Braucht Support", "Manque de support", "Falta apoyo", "Falta suporte",
        ],
        UiKey::DraftGapCore => [
            "缺少核心输出", "缺少核心輸出", "Needs Core", "Нужен кор", "コア火力不足",
            "코어 딜러 부족", "Braucht Core", "Manque de core", "Falta núcleo", "Falta carregador",
        ],
        UiKey::DraftBalanceWaiting => [
            "等待双方阵容落位", "等待雙方陣容落位", "Waiting for picks", "Ожидание пиков", "ピック待機中",
            "픽 대기 중", "Warte auf Picks", "En attente des picks", "Esperando selecciones", "Aguardando escolhas",
        ],
        UiKey::DraftBalanceEven => [
            "双方阵容势均力敌 · 均势对局", "雙方陣容勢均力敵 · 均勢對局", "Even Draft", "Равный драфт", "互角の編成",
            "팽팽한 조합", "Ausgeglichener Draft", "Draft équilibré", "Draft parejo", "Draft equilibrado",
        ],
        UiKey::DraftBalanceRadMatchups => [
            "天辉阵容占优 · 英雄克制领先", "天輝陣容佔優 · 英雄克制領先", "Radiant Favored · Matchups", "Свет сильнее · Контрпики", "ラディアント有利・相性",
            "래디언트 유리 · 상성", "Radiant im Vorteil · Matchups", "Radiant favori · Matchups", "Radiant favorito · Matchups", "Iluminados favorito · Matchups",
        ],
        UiKey::DraftBalanceRadSynergy => [
            "天辉阵容占优 · 团战配合更佳", "天輝陣容佔優 · 團戰配合更佳", "Radiant Favored · Synergy", "Свет сильнее · Синергия", "ラディアント有利・連携",
            "래디언트 유리 · 시너지", "Radiant im Vorteil · Synergie", "Radiant favori · Synergie", "Radiant favorito · Sinergia", "Iluminados favorito · Sinergia",
        ],
        UiKey::DraftBalanceRadOverall => [
            "天辉阵容占优 · 综合强度领先", "天輝陣容佔優 · 綜合強度領先", "Radiant Favored · Overall", "Свет сильнее · Общий перевес", "ラディアント有利・総合力",
            "래디언트 유리 · 종합", "Radiant im Vorteil · Gesamt", "Radiant favori · Global", "Radiant favorito · Global", "Iluminados favorito · Geral",
        ],
        UiKey::DraftBalanceDireMatchups => [
            "夜魇阵容占优 · 后手反制领先", "夜魘陣容佔優 · 後手反制領先", "Dire Favored · Matchups", "Тьма сильнее · Контрпики", "ダイア有利・相性",
            "다이어 유리 · 상성", "Dire im Vorteil · Matchups", "Dire favori · Matchups", "Dire favorito · Matchups", "Temidos favorito · Matchups",
        ],
        UiKey::DraftBalanceDireSynergy => [
            "夜魇阵容占优 · 团战配合更佳", "夜魘陣容佔優 · 團戰配合更佳", "Dire Favored · Synergy", "Тьма сильнее · Синергия", "ダイア有利・連携",
            "다이어 유리 · 시너지", "Dire im Vorteil · Synergie", "Dire favori · Synergie", "Dire favorito · Sinergia", "Temidos favorito · Sinergia",
        ],
        UiKey::DraftBalanceDireOverall => [
            "夜魇阵容占优 · 综合强度领先", "夜魘陣容佔優 · 綜合強度領先", "Dire Favored · Overall", "Тьма сильнее · Общий перевес", "ダイア有利・総合力",
            "다이어 유리 · 종합", "Dire im Vorteil · Gesamt", "Dire favori · Global", "Dire favorito · Global", "Temidos favorito · Geral",
        ],
        UiKey::DraftReasonCounters => [
            "克制", "克制", "Counters", "Контрит", "有利",
            "카운터", "Kontert", "Contre", "Contrarresta", "Countera",
        ],
        UiKey::DraftReasonSynergy => [
            "配合", "配合", "Synergy", "Синергия", "相性",
            "시너지", "Synergie", "Synergie", "Sinergia", "Sinergia",
        ],
        UiKey::DraftReasonDenies => [
            "封锁", "封鎖", "Denies", "Блокирует", "封鎖",
            "차단", "Blockiert", "Bloque", "Bloquea", "Bloqueia",
        ],
        UiKey::DraftReasonHighMetaWr => [
            "版本高胜率", "版本高勝率", "High Winrate", "Высокий винрейт", "高勝率",
            "높은 승률", "Hohe Siegrate", "Taux de victoire élevé", "Alta tasa de victoria", "Alta taxa de vitória",
        ],
        UiKey::DraftReasonThreat => [
            "高危威胁", "高危威脅", "High Threat", "Высокая угроза", "高脅威",
            "높은 위협", "Hohe Gefahr", "Forte menace", "Alta amenaza", "Alta ameaça",
        ],
        UiKey::DraftReasonStrongMeta => [
            "版本强势", "版本強勢", "Strong Meta", "Сильная мета", "現メタ強力",
            "강력한 메타", "Starkes Meta", "Méta fort", "Meta fuerte", "Meta forte",
        ],
        UiKey::MidwaySearchHeroHint => [
            "搜索 31 位迷乱英雄...", "搜尋 31 位迷亂英雄...", "Search 31 Midway heroes...", "Поиск из 31 героя...", "迷乱ヒーローを検索...",
            "미드웨이 영웅 검색...", "Midway-Helden suchen...", "Rechercher un héros...", "Buscar héroe...", "Buscar herói...",
        ],
        UiKey::MidwayBackToPicks => [
            "英雄选择", "英雄選擇", "Hero Picks", "Выбор героя", "ヒーロー選択",
            "영웅 선택", "Heldenwahl", "Choix héros", "Héroes", "Heróis",
        ],
        UiKey::MidwayBaseItemHint => [
            "基础装备 · 商店直购", "基礎裝備 · 商店直購", "Basic item · Buy in shop", "Базовый предмет · Прямая покупка", "基本装備・ショップ直接購入",
            "기본 아이템 · 상점 직접 구매", "Basisgegenstand · Direktkauf", "Objet de base · Achat direct", "Objeto básico · Compra directa", "Item básico · Compra direta",
        ],
        UiKey::MidwayOwnedTag => [
            "已有", "已有", "Owned", "Есть", "所持",
            "보유", "Besitzt", "Acquis", "Tuyo", "Possui",
        ],
        UiKey::MidwayNoKitsHint => [
            "暂无该流派出装方案", "暫無此流派出裝方案", "No builds available yet", "Сборок пока нет", "この流派のビルドはまだありません",
            "이 빌드의 아이템 조합이 없습니다", "Noch keine Builds verfügbar", "Aucun build disponible", "Sin builds disponibles", "Sem builds disponíveis",
        ],
        UiKey::MidwayRecipeScroll => [
            "合成卷轴", "合成捲軸", "Recipe", "Рецепт", "レシピ",
            "조합법", "Rezept", "Recette", "Receta", "Receita",
        ],
        UiKey::MidwayTeammateHasAura => [
            "队友已有", "隊友已有", "Ally has", "У союзника", "味方所持",
            "아군 보유", "Verbündeter hat", "Allié possède", "Aliado tiene", "Aliado possui",
        ],
        UiKey::MidwayAllyAuraBtn => [
            "队友已出", "隊友已出", "Ally Aura", "У союзника", "味方済",
            "아군 보유", "Team-Aura", "Aura allié", "Aura aliado", "Aura aliado",
        ],
        UiKey::MidwayAuraSwappedPrefix => [
            "⇄ 替补", "⇄ 替補", "⇄ Swap", "⇄ Замена", "⇄ 代替",
            "⇄ 대체", "⇄ Ersatz", "⇄ Rempl.", "⇄ Cambio", "⇄ Troca",
        ],
        UiKey::MidwayAuraUndoBtn => [
            "恢复", "恢復", "Undo", "Вернуть", "戻す",
            "복원", "Zurück", "Annuler", "Deshacer", "Desfazer",
        ],
        UiKey::MidwayAuraSwappedOrig => [
            "原", "原", "Was", "Был", "元",
            "기존", "Vorher", "Orig.", "Antes", "Antes",
        ],
        UiKey::MidwayArchSelectHero => [
            "请先选择英雄", "請先選擇英雄", "Select a hero first", "Сначала выберите героя", "先にヒーローを選択",
            "먼저 영웅을 선택하세요", "Zuerst Helden wählen", "Choisissez d'abord un héros", "Elige un héroe primero", "Escolha um herói primeiro",
        ],
        UiKey::MidwayArchBestSingleWr => [
            "主流通关流派", "主流通關流派", "Mainstream Clear", "Основной билд", "主流クリア構成",
            "주류 클리어 빌드", "Mainstream-Clear", "Build principal", "Build principal", "Build principal",
        ],
        UiKey::MidwayArchBestHighDiffWr => [
            "高难首选流派", "高難首選流派", "Top High-Difficulty Build", "Лучший билд высокой сложности", "高難度主力構成",
            "고난이도 주력 빌드", "Top-Build für hohe Schwierigkeit", "Meilleur build haute difficulté", "Mejor build de alta dificultad", "Melhor build de alta dificuldade",
        ],
        UiKey::MidwayArchTeamFrontline => [
            "承伤", "承傷", "Durability", "Стойкость", "耐久",
            "내구력", "Widerstand", "Résistance", "Resistencia", "Resistência",
        ],
        UiKey::MidwayArchTeamPhysical => [
            "物理", "物理", "Physical", "Физический", "物理",
            "물리", "Physisch", "Physique", "Físico", "Físico",
        ],
        UiKey::MidwayArchTeamMagic => [
            "魔法", "魔法", "Magic", "Магия", "魔法",
            "마법", "Magie", "Magie", "Magia", "Magia",
        ],
        UiKey::MidwayArchTeamHeal => [
            "治疗", "治療", "Healing", "Лечение", "回復",
            "치유", "Heilung", "Soin", "Curación", "Cura",
        ],
        UiKey::MidwayArchSouvFitPrefix => [
            "纪念品契合：", "紀念品契合：", "Souvenir fit: ", "Реликвия: ", "記念品適合：",
            "유물 적합: ", "Relikt passt: ", "Souvenir adapté : ", "Reliquia afín: ", "Relíquia afim: ",
        ],
        UiKey::MidwayArchFillTeamPrefix => [
            "补团队", "補團隊", "Fills team ", "Для команды: ", "編成補強・",
            "팀 보강: ", "Ergänzt Team: ", "Complète l'équipe : ", "Cubre equipo: ", "Completa time: ",
        ],
        UiKey::MidwayHeroPickGapFront => [
            "补承伤耐久", "補承傷耐久", "Fills durability", "Нужна стойкость", "耐久を補強",
            "내구력 보강", "Ergänzt Widerstandskraft", "Renforce la résistance", "Cubre resistencia", "Reforça resistência",
        ],
        UiKey::MidwayHeroPickGapRphys => [
            "补远程物理输出", "補遠程物理輸出", "Fills ranged physical", "Нужен дальний физ. урон", "遠距離物理を補強",
            "원거리 물리 딜 보강", "Ergänzt Fernkampf-Schaden", "Ajoute des dégâts physiques", "Cubre daño físico a distancia", "Reforça dano físico à distância",
        ],
        UiKey::MidwayHeroPickGapMagic => [
            "补魔法清场", "補魔法清場", "Fills magic waveclear", "Нужна магическая зачистка", "魔法範囲火力を補強",
            "마법 광역 딜 보강", "Ergänzt Magie-Flächenschaden", "Ajoute du nettoyage magique", "Cubre limpieza mágica", "Reforça limpeza mágica",
        ],
        UiKey::MidwayHeroPickGapHeal => [
            "补团队治疗", "補團隊治療", "Fills team healing", "Нужно лечение", "チーム回復補強",
            "팀 치유 보강", "Ergänzt Team-Heilung", "Renforce les soins", "Cubre curación", "Reforça cura do time",
        ],
        UiKey::MidwayHeroPickStrongSynergy => [
            "队友配合强", "隊友配合強", "Strong ally synergy", "Сильная синергия", "味方連携強",
            "아군 시너지 강함", "Starke Synergie", "Forte synergie", "Fuerte sinergia", "Forte sinergia",
        ],
        UiKey::MidwayHeroPickWithAllySynergy => [
            "与队友配合强", "與隊友配合強", "Strong ally synergy", "Сильная синергия с командой", "味方との相性抜群",
            "아군과 시너지 강함", "Starke Team-Synergie", "Forte synergie d'équipe", "Gran sinergia con aliados", "Ótima sinergia com aliados",
        ],
        UiKey::MidwayHeroPickRoleFront => [
            "耐久承伤核心", "耐久承傷核心", "Durability core", "Ядро стойкости", "耐久要員",
            "내구력 핵심", "Widerstandskern", "Noyau de résistance", "Núcleo de resistencia", "Núcleo de resistência",
        ],
        UiKey::MidwayHeroPickRoleHeal => [
            "团队治疗续航", "團隊治療續航", "Team healing sustain", "Лечение и сустейн", "チーム回復維持",
            "팀 치유 및 유지력", "Team-Heilung & Sustain", "Soin et tenue d'équipe", "Curación y aguante", "Cura e sustentação",
        ],
        UiKey::MidwayHeroPickRoleMagic => [
            "魔法爆发清场", "魔法爆發清場", "Magic burst clear", "Магический урон и зачистка", "魔法バースト殲滅",
            "마법 폭딜 광역", "Magie-Burst-Clear", "Burst magique de zone", "Daño mágico en área", "Explosão mágica em área",
        ],
        UiKey::MidwayHeroPickRoleRphys => [
            "远程物理输出", "遠程物理輸出", "Ranged physical carry", "Дальний физический урон", "遠距離物理アタッカー",
            "원거리 물리 딜러", "Fernkampf-Schadensausteiler", "Dégâts physiques à distance", "Daño físico a distancia", "Dano físico à distância",
        ],
        UiKey::MidwaySecAugments => [
            "强化", "強化", "Augments", "Усиления", "強化",
            "강화", "Augments", "Améliorations", "Mejoras", "Aprimoramentos",
        ],
        UiKey::MidwaySecSkillRoute => [
            "加点路线", "加點路線", "Ability Build", "Прокачка", "スキル振り",
            "스킬 순서", "Skill-Route", "Ordre sorts", "Habilidades", "Habilidades",
        ],
        UiKey::MidwaySecSouvenirs => [
            "纪念品", "紀念品", "Souvenirs", "Реликвии", "記念品",
            "기념품", "Relikte", "Souvenirs", "Reliquias", "Relíquias",
        ],
        UiKey::MidwayRarityCommon => [
            "普通", "普通", "Common", "Обычный", "コモン",
            "일반", "Gewöhnlich", "Commun", "Común", "Comum",
        ],
        UiKey::MidwayRarityUncommon => [
            "罕见", "罕見", "Uncommon", "Необычный", "アンコモン",
            "고급", "Ungewöhnlich", "Peu commun", "Poco común", "Incomum",
        ],
        UiKey::MidwayRarityRare => [
            "稀有", "稀有", "Rare", "Редкий", "レア",
            "희귀", "Selten", "Rare", "Raro", "Raro",
        ],
        UiKey::MidwayRarityLegendary => [
            "传说", "傳說", "Legendary", "Легендарный", "レジェンダリー",
            "전설", "Legendär", "Légendaire", "Legendario", "Lendário",
        ],
        UiKey::MidwayAugActiveSlot => [
            "需主动装备", "需主動裝備", "Active Item", "Активный предмет", "発動装備枠",
            "사용형 장비", "Aktiver Gegenstand", "Objet actif", "Objeto activo", "Item ativo",
        ],
        UiKey::MidwayAugAnySlot => [
            "任意装备孔", "任意裝備孔", "Any Slot", "Любой слот", "全装備枠",
            "모든 슬롯", "Beliebiger Slot", "Tout emplacement", "Cualquier ranura", "Qualquer espaço",
        ],
        UiKey::MidwayAugBestPrefix => [
            "适配：", "適配：", "Best on: ", "Лучше в: ", "最適装備：",
            "최적 장착: ", "Optimal in: ", "Idéal sur : ", "Mejor en: ", "Melhor em: ",
        ],
        UiKey::MidwaySkillCustomTag => [
            "自定义", "自訂", "Custom", "Свой", "カスタム",
            "사용자", "Eigen", "Perso", "Custom", "Custom",
        ],
        UiKey::MidwaySkillFirst3Prefix => [
            "前 3 级加点：", "前 3 級加點：", "Levels 1–3: ", "Уровни 1–3: ", "序盤 Lv1–3：",
            "초반 1–3레벨: ", "Stufe 1–3: ", "Niveaux 1–3 : ", "Niveles 1–3: ", "Níveis 1–3: ",
        ],
        UiKey::MidwaySkillRank1 => [
            "主升", "主升", "1st", "Макс 1", "最優先",
            "1순위", "Prio 1", "1er", "1ª", "1ª",
        ],
        UiKey::MidwaySkillRank2 => [
            "副升", "副升", "2nd", "Макс 2", "第2優先",
            "2순위", "Prio 2", "2e", "2ª", "2ª",
        ],
        UiKey::MidwaySkillRank3 => [
            "次升", "次升", "3rd", "Макс 3", "第3優先",
            "3순위", "Prio 3", "3e", "3ª", "3ª",
        ],
        UiKey::MidwaySkillRank4 => [
            "后升", "後升", "4th", "Макс 4", "最後",
            "4순위", "Prio 4", "4e", "4ª", "4ª",
        ],
        UiKey::MidwaySkillUltTag => [
            "终极技能", "終極技能", "Ultimate", "Ультимейт", "アルティメット",
            "궁극기", "Ultimate", "Ultime", "Definitiva", "Ultimate",
        ],
        UiKey::MidwaySouvOwnedCountPrefix => [
            "已持有", "已持有", "Owned", "Получено", "所持",
            "보유", "Im Besitz", "Acquis", "Obtenidos", "Obtidos",
        ],
        UiKey::MidwaySouvNeutralArchTag => [
            "体系核心", "體系核心", "Build Core", "Ядро ветки", "軸コア",
            "빌드 핵심", "Build-Kern", "Cœur build", "Núcleo", "Núcleo",
        ],
        UiKey::MidwayGoldBuyable => [
            "可购买", "可購買", "Affordable", "Доступно", "購入可能",
            "구매 가능", "Kaufbar", "Achetable", "Comprable", "Comprável",
        ],
        UiKey::MidwayGoldRemaining => [
            "还差 ", "還差 ", "Need ", "Нужно ", "残り ",
            "부족 ", "Fehlt ", "Manque ", "Falta ", "Falta ",
        ],
        UiKey::MidwayAntiqueDropHint => [
            "无配方 · 商店或访客直接获取", "無配方 · 商店或訪客直接獲取", "No recipe · Direct from Shop or Visitor", "Без рецепта · Лавка или гость", "レシピなし・ショップまたは訪問者から入手",
            "조합법 없음 · 상점 또는 방문객 획득", "Kein Rezept · Direkt im Shop oder bei Besuchern", "Sans recette · Boutique ou visiteur", "Sin receta · Directo en tienda o visitante", "Sem receita · Direto na loja ou visitante",
        ],
        UiKey::MidwayStarItemBtn => [
            "收藏装备", "收藏裝備", "Star", "В избранное", "お気に入り",
            "즐겨찾기", "Merken", "Suivre", "Seguir", "Favoritar",
        ],
        UiKey::MidwayStarredItemBtn => [
            "已收藏", "已收藏", "Starred", "В избранном", "登録済み",
            "등록됨", "Gemerkt", "Suivi", "Seguido", "Favorito",
        ],
        UiKey::MidwayRecipeBackParent => [
            "返回上级", "返回上級", "Back", "Назад", "戻る",
            "뒤로", "Zurück", "Retour", "Volver", "Voltar",
        ],
        UiKey::MidwaySwitchBtn => [
            "切换", "切換", "Switch", "Сменить", "切替",
            "전환", "Wechseln", "Changer", "Cambiar", "Trocar",
        ],
        UiKey::OverlayCloseFirstSuffix => [
            "请先关闭弹窗", "請先關閉彈窗", "Close popup first", "Сначала закройте окно", "先にウィンドウを閉じてください",
            "먼저 팝업을 닫으세요", "Fenster zuerst schließen", "Fermez d'abord la fenêtre", "Cierra la ventana primero", "Feche a janela primeiro",
        ],
        UiKey::OverlayStarredAug => [
            "★ 已收藏", "★ 已收藏", "★ Starred", "★ Избранное", "★ 登録済み",
            "★ 즐겨찾기", "★ Gemerkt", "★ Suivi", "★ Favorito", "★ Favorito",
        ],
        UiKey::OverlayDataDiffPrefix => [
            "占比", "佔比", "Pick Rate", "Доля", "採用率",
            "선택률", "Rate", "Taux", "Tasa", "Taxa",
        ],
        UiKey::OverlayVisitorDuplicateTop => [
            "#1 复制此件", "#1 複製此件", "#1 DUPLICATE", "#1 КОПИЯ", "#1 複製推奨",
            "#1 복제 추천", "#1 DUPLIZ.", "#1 DUPLIQUER", "#1 DUPLICAR", "#1 DUPLICAR",
        ],
        UiKey::OverlayVisitorDuplicateAlt => [
            "#2 备选", "#2 備選", "#2 ALT", "#2 ЗАПАС", "#2 候補",
            "#2 차선", "#2 ALT", "#2 ALT", "#2 ALT", "#2 ALT",
        ],
        UiKey::OverlayVisitorTuneTop => [
            "#1 重洗此件", "#1 重洗此件", "#1 TUNE", "#1 СБРОС", "#1 再抽選",
            "#1 재조정", "#1 ANPASSEN", "#1 RÉGLER", "#1 AJUSTAR", "#1 AJUSTAR",
        ],
        UiKey::OverlayVisitorScrapTop => [
            "#1 拆解此件", "#1 拆解此件", "#1 SCRAP", "#1 РАЗБОР", "#1 分解推奨",
            "#1 분해 추천", "#1 ZERLEGEN", "#1 RECYCLER", "#1 RECICLAR", "#1 RECICLAR",
        ],
        UiKey::OverlayVisitorGiveTop => [
            "#1 献礼此件", "#1 獻禮此件", "#1 OFFER", "#1 ОТДАТЬ", "#1 献上推奨",
            "#1 헌납 추천", "#1 ANBIETEN", "#1 OFFRIR", "#1 OFRECER", "#1 OFERECER",
        ],
        UiKey::OverlayVisitorLeave => [
            "直接离开", "直接離開", "LEAVE", "УЙТИ", "離れる",
            "나가기", "VERLASSEN", "QUITTER", "SALIR", "SAIR",
        ],
        UiKey::AboutAuthorLabel => [
            "作者", "作者", "Author", "Автор", "作者",
            "제작자", "Autor", "Auteur", "Autor", "Autor",
        ],
        UiKey::AboutReleaseNotes => [
            "更新日志", "更新日誌", "Release Notes", "Изменения", "更新履歴",
            "변경 내역", "Änderungen", "Notes de version", "Notas de versión", "Notas da versão",
        ],
        UiKey::AboutNoNotes => [
            "当前版本已稳定运行", "目前版本已穩定執行", "Running current stable release", "Установлена стабильная версия", "現在の安定版が稼働中です",
            "안정 버전 실행 중", "Aktuelle stabile Version aktiv", "Version stable en cours", "Versión estable activa", "Versão estável ativa",
        ],
        UiKey::DraftClearPicks => [
            "清空当前选人", "清空目前選角", "Clear Current Draft", "Очистить текущий драфт", "現在のピックをクリア",
            "현재 밴픽 초기화", "Aktuellen Draft leeren", "Effacer le draft actuel", "Limpiar selección actual", "Limpar seleção atual",
        ],
        UiKey::MidwayMoreBuilds => [
            "更多出装方案", "更多出裝方案", "More Builds", "Другие сборки", "他のビルド",
            "다른 빌드", "Weitere Builds", "Autres builds", "Más builds", "Mais builds",
        ],
        UiKey::MidwayExpandMoreRecAugments => [
            "展开更多推荐强化", "展開更多推薦強化", "More Recommended Augments", "Ещё рекомендуемые усиления", "おすすめ強化をさらに表示",
            "추천 강화 더 보기", "Weitere empfohlene Augments", "Plus d'améliorations recommandées", "Más mejoras recomendadas", "Mais aprimoramentos recomendados",
        ],
        UiKey::MidwayExpandAllAugments => [
            "展开全部可选强化", "展開全部可選強化", "Show All Augments", "Показать все усиления", "すべての強化を表示",
            "전체 강화 펼치기", "Alle Augments anzeigen", "Afficher toutes les améliorations", "Mostrar todas las mejoras", "Mostrar todos os aprimoramentos",
        ],
        UiKey::MidwayCollapseList => [
            "收起", "收起", "Collapse", "Свернуть", "折りたたむ",
            "접기", "Einklappen", "Réduire", "Contraer", "Recolher",
        ],
        UiKey::MidwayExpandAllSouvenirs => [
            "展开全部纪念品", "展開全部紀念品", "Show All Souvenirs", "Показать все реликвии", "すべての記念品を表示",
            "전체 기념품 펼치기", "Alle Relikte anzeigen", "Afficher tous les souvenirs", "Mostrar todas las reliquias", "Mostrar todas as relíquias",
        ],
        UiKey::MidwayModeKit => [
            "套装", "套裝", "Kit", "Набор", "セット",
            "세트", "Set", "Pack", "Set", "Conjunto",
        ],
        UiKey::MidwayModeCustom => [
            "自选", "自選", "Custom", "Свой", "カスタム",
            "직접", "Eigen", "Perso", "Propio", "Próprio",
        ],
        UiKey::MidwayCustomSelectedCount => [
            "已自选", "已自選", "Selected", "Выбрано", "選択中",
            "선택됨", "Gewählt", "Choisis", "Elegidos", "Escolhidos",
        ],
        UiKey::MidwayCustomItemsEmptyHint => [
            "点击右侧星标勾选自选装备目标", "點擊右側星標勾選自選裝備目標", "Star items below as custom targets", "Отметьте предметы ниже как цели", "右の星を押して目標装備を選択",
            "오른쪽 별표를 눌러 목표 장비 선택", "Items rechts als eigene Ziele markieren", "Étoilez des objets ci-dessous", "Marca objetos abajo como objetivos", "Marque itens abaixo como alvos",
        ],
        UiKey::MidwayCustomAugsEmptyHint => [
            "点击下方强化勾选自选词条", "點擊下方強化勾選自選詞條", "Click augments below to track", "Выберите усиления ниже", "下の強化をクリックして選択",
            "아래 강화를 클릭해 선택", "Augments unten zum Verfolgen wählen", "Cliquez sur les améliorations ci-dessous", "Haz clic en mejoras abajo", "Clique nos aprimoramentos abaixo",
        ],
        UiKey::MidwayImportKit => [
            "导入套装", "匯入套裝", "Import Kit", "Импорт набора", "セット取込",
            "세트 불러오기", "Set laden", "Importer kit", "Importar kit", "Importar kit",
        ],
        UiKey::MidwayClearCustom => [
            "清空", "清空", "Clear", "Очистить", "クリア",
            "초기화", "Leeren", "Effacer", "Limpiar", "Limpar",
        ],
        UiKey::MidwaySkillBaked10Prefix => [
            "前 10 级加点：", "前 10 級加點：", "Levels 1–10: ", "Уровни 1–10: ", "Lv1–10：",
            "1–10레벨: ", "Stufe 1–10: ", "Niveaux 1–10 : ", "Niveles 1–10: ", "Níveis 1–10: ",
        ],
        UiKey::AboutAcknowledgmentsTitle => [
            "开源许可与数据参考", "開源許可與資料參考", "Open Source & References", "Открытый код и данные", "オープンソース・参照元",
            "오픈소스 및 데이터 출처", "Open Source & Referenzen", "Open source et références", "Código abierto y referencias", "Código aberto e referências",
        ],
        UiKey::AboutOpenSourceHeading => [
            "捆绑 / 链接的开源软件与模型", "捆綁 / 連結的開源軟體與模型", "Bundled Open-Source Software & Models", "Открытое ПО и модели", "同梱オープンソース・モデル",
            "포함된 오픈소스 및 모델", "Open-Source-Software & Modelle", "Logiciels open source et modèles", "Software libre y modelos", "Software livre e modelos",
        ],
        UiKey::AboutPublicDataHeading => [
            "公开社区统计与 Wiki 参考", "公開社群統計與 Wiki 參考", "Public Community Stats & Wiki", "Публичная статистика и Wiki", "公開統計・コミュニティ Wiki",
            "공개 통계 및 위키 참고", "Öffentliche Statistiken & Wiki", "Statistiques publiques et Wiki", "Estadísticas públicas y Wiki", "Estatísticas públicas e Wiki",
        ],
        UiKey::AboutValveDisclaimer => [
            "DBT 为独立免费开源社区工具，与 Valve Corporation 无关且未获其背书。Dota 2 及英雄/物品名称与图标归 Valve Corporation 所有。",
            "DBT 為獨立免費開源社群工具，與 Valve Corporation 無關且未獲其背書。Dota 2 及英雄/物品名稱與圖示歸 Valve Corporation 所有。",
            "DBT is an independent, free, open-source community tool not affiliated with or endorsed by Valve Corporation. Dota 2 names and icons belong to Valve Corporation.",
            "DBT — независимый бесплатный инструмент сообщества, не связанный с Valve Corporation. Dota 2 и все игровые названия и иконки принадлежат Valve Corporation.",
            "DBT は独立した無料のオープンソースツールであり、Valve Corporation とは無関係です。Dota 2 およびゲーム内の名称・アイコンは Valve Corporation に帰属します。",
            "DBT는 Valve Corporation과 무관한 독립 무료 오픈소스 커뮤니티 도구입니다. Dota 2 및 게임 내 이름과 아이콘은 Valve Corporation의 자산입니다.",
            "DBT ist ein unabhängiges, kostenloses Open-Source-Community-Tool ohne Verbindung zu Valve Corporation. Dota 2 sowie Spielnamen und Symbole gehören Valve Corporation.",
            "DBT est un outil communautaire open source gratuit, non affilié à Valve Corporation. Dota 2 ainsi que les noms et icônes du jeu appartiennent à Valve Corporation.",
            "DBT es una herramienta comunitaria gratuita de código abierto sin afiliación con Valve Corporation. Dota 2 y sus nombres e iconos pertenecen a Valve Corporation.",
            "DBT é uma ferramenta comunitária gratuita de código aberto sem afiliação com a Valve Corporation. Dota 2 e seus nomes e ícones pertencem à Valve Corporation.",
        ],
        UiKey::AboutFeedbackLabel => [
            "问题反馈", "問題回饋", "Feedback & Issues", "Обратная связь", "フィードバック",
            "피드백 및 제보", "Feedback & Probleme", "Retours et bugs", "Comentarios y errores", "Feedback e problemas",
        ],
        UiKey::VisitorHeldPrefix => [
            "访客寄存", "訪客寄存", "Held by Visitor", "На хранении", "訪問者預かり",
            "방문자 보관", "Beim Besucher", "En garde", "En custodia", "Em custódia",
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
    #[serde(default)]
    affixes: BTreeMap<String, [String; 10]>,
}

fn catalog() -> &'static DotaI18nCatalog {
    static CAT: OnceLock<DotaI18nCatalog> = OnceLock::new();
    CAT.get_or_init(|| {
        const RAW: &[u8] = include_bytes!("../../assets/i18n_dota2.json");
        serde_json::from_slice(RAW).expect("embedded assets/i18n_dota2.json must be valid")
    })
}

fn canonical_item_key(id: &str) -> &str {
    let base = id
        .strip_suffix("_str")
        .or_else(|| id.strip_suffix("_agi"))
        .or_else(|| id.strip_suffix("_int"))
        .filter(|b| {
            matches!(
                *b,
                "item_vambrace"
                    | "item_dc_vambrace"
                    | "item_power_treads"
                    | "item_apex"
                    | "item_dc_apex"
            )
        })
        .unwrap_or(id);
    match base {
        "item_apex" => "item_dc_apex",
        "item_arcanists_armor" => "item_dc_arcanists_armor",
        "item_ballista" => "item_dc_ballista",
        "item_boots_of_bearing" => "item_dc_boots_of_bearing",
        "item_devils_will" => "item_dc_devils_will",
        "item_elven_tunic" => "item_dc_elven_tunic",
        "item_enchanted_quiver" => "item_dc_enchanted_quiver",
        "item_fairy_trinket" => "item_dc_fairy_trinket",
        "item_force_boots" => "item_dc_force_boots",
        "item_giants_ring" => "item_dc_giants_ring",
        "item_havoc_hammer" => "item_dc_havoc_hammer",
        "item_keen_optic" => "item_dc_keen_optic",
        "item_khanda" => "item_dc_khanda",
        "item_minotaur_horn" => "item_dc_minotaur_horn",
        "item_paladin_sword" => "item_dc_paladin_sword",
        "item_penta_edged_sword" => "item_dc_penta_edged_sword",
        "item_princes_knife" => "item_dc_princes_knife",
        "item_quickening_charm" => "item_dc_quickening_charm",
        "item_spell_prism" => "item_dc_spell_prism",
        "item_telescope" => "item_dc_telescope",
        "item_timeless_relic" => "item_dc_timeless_relic",
        "item_tranquil_boots" => "item_dc_tranquil_boots",
        "item_trickster_cloak" => "item_dc_trickster_cloak",
        "item_trident" => "item_dc_trident",
        "item_vambrace" => "item_dc_vambrace",
        "item_vermillion_robe" => "item_dc_vermillion_robe",
        "item_vindicators_axe" => "item_dc_vindicators_axe",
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
    let fb = match lang {
        Language::ZhCn | Language::ZhTw => fallback_zh,
        _ => fallback_en,
    };
    let fb_trim = fb.trim();
    if fb_trim.is_empty() || fb_trim.starts_with("item_") {
        humanize_item_id_fallback(item_id)
    } else {
        fb_trim.to_string()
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
    let fb = match lang {
        Language::ZhCn | Language::ZhTw => fallback_zh,
        _ => fallback_en,
    };
    let fb_trim = fb.trim();
    if fb_trim.is_empty() || fb_trim.starts_with("item_") {
        humanize_item_id_fallback(id_or_short)
    } else {
        fb_trim.to_string()
    }
}

fn humanize_item_id_fallback(item_id: &str) -> String {
    let trimmed = item_id
        .trim()
        .strip_prefix("item_dark_carnival_relic_")
        .or_else(|| item_id.trim().strip_prefix("item_dark_carnival_"))
        .or_else(|| item_id.trim().strip_prefix("item_dc_"))
        .or_else(|| item_id.trim().strip_prefix("item_"))
        .unwrap_or(item_id.trim());
    let words: Vec<String> = trimmed
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = String::new();
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                    out
                }
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        "Item".to_string()
    } else {
        words.join(" ")
    }
}

/// Official Dota 2 localized item name by item ID only (backed by embedded 10-language catalog).
pub fn item_name_by_id(lang: Language, item_id: &str) -> String {
    let low = item_id.trim().to_ascii_lowercase();
    let key = canonical_item_key(&low);
    let items = &catalog().items;
    if let Some(arr) = items.get(key) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    if let Some(rest) = key.strip_prefix("item_") {
        let dc_key = format!("item_dc_{rest}");
        if let Some(arr) = items.get(&dc_key) {
            let s = &arr[lang.index()];
            if !s.is_empty() {
                return s.clone();
            }
        }
    }
    if let Some(rest) = key.strip_prefix("item_dc_") {
        let plain_key = format!("item_{rest}");
        if let Some(arr) = items.get(&plain_key) {
            let s = &arr[lang.index()];
            if !s.is_empty() {
                return s.clone();
            }
        }
    }
    humanize_item_id_fallback(&low)
}

/// Official localized affix display name across all 10 languages by `affix_id`
/// (backed by all 830 baked entries in `assets/i18n_dota2.json`; zero raw snake_case IDs).
pub fn affix_name(lang: Language, affix_id: &str, fallback_zh: &str, fallback_en: &str) -> String {
    let low = affix_id.trim().to_ascii_lowercase();
    let affixes = &catalog().affixes;
    if let Some(arr) = affixes.get(&low) {
        let s = &arr[lang.index()];
        if !s.is_empty() {
            return s.clone();
        }
    }
    if !low.starts_with("item_dark_carnival_affix_") {
        let prefixed = format!("item_dark_carnival_affix_{low}");
        if let Some(arr) = affixes.get(&prefixed) {
            let s = &arr[lang.index()];
            if !s.is_empty() {
                return s.clone();
            }
        }
    }
    match lang {
        Language::ZhCn => {
            if !fallback_zh.is_empty() && !fallback_zh.contains("item_") {
                fallback_zh.to_string()
            } else {
                "强化".to_string()
            }
        }
        Language::ZhTw => {
            if !fallback_zh.is_empty() && !fallback_zh.contains("item_") {
                fallback_zh.to_string()
            } else {
                "強化".to_string()
            }
        }
        Language::EnUs
        | Language::RuRu
        | Language::JaJp
        | Language::KoKr
        | Language::DeDe
        | Language::FrFr
        | Language::EsEs
        | Language::PtBr => {
            if !fallback_en.is_empty()
                && !fallback_en.starts_with("item_dark_carnival_")
                && !contains_cjk(fallback_en)
            {
                fallback_en.to_string()
            } else {
                match lang {
                    Language::ZhCn => "强化",
                    Language::ZhTw => "強化",
                    Language::EnUs => "Augment",
                    Language::RuRu => "Усиление",
                    Language::JaJp => "強化",
                    Language::KoKr => "강화",
                    Language::DeDe => "Augment",
                    Language::FrFr => "Amélioration",
                    Language::EsEs => "Mejora",
                    Language::PtBr => "Aprimoramento",
                }
                .to_string()
            }
        }
    }
}

/// Convenience affix lookup by ID alone (uses embedded 10-language catalog).
pub fn affix_name_by_id(lang: Language, affix_id: &str) -> String {
    affix_name(lang, affix_id, "", "")
}

/// Localized 10-language display name for a hero skill target key (e.g. `arc_warden_flux_dc`).
/// Resolves via any matching affix in `MidwayDb` through `affix_name(lang, ...)` and extracts the
/// skill head before `·` or ` - `, never leaking raw snake_case internal keys or empty strings.
pub fn skill_target_display_name(
    lang: Language,
    db: &crate::core::midway::data::MidwayDb,
    skill_target: &str,
) -> String {
    let target = skill_target.trim();
    if target.is_empty() {
        return String::new();
    }
    let extract_head = |id: &str, zh: &str, en: &str| -> Option<String> {
        let full = affix_name(lang, id, zh, en);
        let head = full
            .split('·')
            .next()
            .unwrap_or(&full)
            .split(" - ")
            .next()
            .unwrap_or(&full)
            .trim();
        if !head.is_empty() && !head.contains('_') {
            Some(head.to_string())
        } else {
            None
        }
    };
    let norm_skill_target = |s: &str| -> String {
        let s = s.trim();
        let s = s.strip_suffix("_dc").unwrap_or(s);
        s.replace("_dc_", "_")
    };
    let target_norm = norm_skill_target(target);
    if let Some(af) = db.raw.affixes.iter().find(|af| {
        af.target.trim() == target
            && !matches!(
                af.pool.as_str(),
                "Item" | "Eldritch" | "EventNPC" | "Souvenir"
            )
    }) {
        if let Some(head) = extract_head(&af.id, &af.zh, &af.en) {
            return head;
        }
    }
    if let Some(af) = db.raw.affixes.iter().find(|af| {
        norm_skill_target(&af.target) == target_norm
            && !matches!(
                af.pool.as_str(),
                "Item" | "Eldritch" | "EventNPC" | "Souvenir"
            )
    }) {
        if let Some(head) = extract_head(&af.id, &af.zh, &af.en) {
            return head;
        }
    }
    if let Some(af) = db.raw.affixes.iter().find(|af| {
        af.target.trim() == target || norm_skill_target(&af.target) == target_norm
    }) {
        if let Some(head) = extract_head(&af.id, &af.zh, &af.en) {
            return head;
        }
    }
    let stripped = target.strip_suffix("_dc").unwrap_or(target);
    let words: Vec<String> = stripped
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = String::new();
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                    out
                }
                None => String::new(),
            }
        })
        .collect();
    words.join(" ")
}

/// Format Captain's Mode 24-step turn badge naturally in all 10 languages.
pub fn format_cm_step_label(
    lang: Language,
    step_num: u8,
    side_label: &str,
    act_label: &str,
) -> String {
    match lang {
        Language::ZhCn => format!("第 {step_num}/24 手 · {side_label}{act_label}"),
        Language::ZhTw => format!("第 {step_num}/24 手 · {side_label}{act_label}"),
        Language::JaJp => format!("第{step_num}/24手 · {side_label}{act_label}"),
        Language::KoKr => format!("{step_num}/24단계 · {side_label} {act_label}"),
        _ => format!(
            "{} {step_num}/24 · {side_label} {act_label}",
            tr(lang, UiKey::DraftStepPrefix)
        ),
    }
}

// ==================== V2b Strongly-Typed Overlay Formatters (10-Lang Exhaustive) ====================

/// Exhaustive 10-language formatter for minimalist 4-verb `OverlayTag` (zero `_` wildcard on `Language`).
pub fn format_overlay_tag(
    lang: Language,
    tag: &crate::core::midway::shop::OverlayTag,
) -> String {
    use crate::core::midway::shop::OverlayTag;
    match tag {
        OverlayTag::Finish(n) => match lang {
            Language::ZhCn => format!("合成 {n}"),
            Language::ZhTw => format!("合成 {n}"),
            Language::EnUs => format!("FINISH {n}"),
            Language::RuRu => format!("СОБРАТЬ {n}"),
            Language::JaJp => format!("合成 {n}"),
            Language::KoKr => format!("조합 {n}"),
            Language::DeDe => format!("BAUEN {n}"),
            Language::FrFr => format!("FORGER {n}"),
            Language::EsEs => format!("CREAR {n}"),
            Language::PtBr => format!("MONTAR {n}"),
        },
        OverlayTag::Buy(n) => match lang {
            Language::ZhCn => format!("购买 {n}"),
            Language::ZhTw => format!("購買 {n}"),
            Language::EnUs => format!("BUY {n}"),
            Language::RuRu => format!("КУПИТЬ {n}"),
            Language::JaJp => format!("購入 {n}"),
            Language::KoKr => format!("구매 {n}"),
            Language::DeDe => format!("KAUFEN {n}"),
            Language::FrFr => format!("ACHETER {n}"),
            Language::EsEs => format!("COMPRAR {n}"),
            Language::PtBr => format!("COMPRAR {n}"),
        },
        OverlayTag::Pin => match lang {
            Language::ZhCn => "锁定",
            Language::ZhTw => "鎖定",
            Language::EnUs => "PIN",
            Language::RuRu => "ЗАКРЕПИТЬ",
            Language::JaJp => "固定",
            Language::KoKr => "고정",
            Language::DeDe => "FIXIEREN",
            Language::FrFr => "ÉPINGLER",
            Language::EsEs => "FIJAR",
            Language::PtBr => "FIXAR",
        }
        .to_string(),
        OverlayTag::Unpin => match lang {
            Language::ZhCn => "解锁",
            Language::ZhTw => "解鎖",
            Language::EnUs => "UNPIN",
            Language::RuRu => "ОТКРЕПИТЬ",
            Language::JaJp => "解除",
            Language::KoKr => "해제",
            Language::DeDe => "LÖSEN",
            Language::FrFr => "DÉSÉPING.",
            Language::EsEs => "SOLTAR",
            Language::PtBr => "DESAFIXAR",
        }
        .to_string(),
        OverlayTag::ExtraPin => match lang {
            Language::ZhCn => "★自选",
            Language::ZhTw => "★自選",
            Language::EnUs => "★ PINNED",
            Language::RuRu => "★ ВЫБОР",
            Language::JaJp => "★選択",
            Language::KoKr => "★직접선택",
            Language::DeDe => "★ MERKER",
            Language::FrFr => "★ CHOIX",
            Language::EsEs => "★ ELEGIDO",
            Language::PtBr => "★ ESCOLHA",
        }
        .to_string(),
        OverlayTag::PartOverpricedOffbuild => match lang {
            Language::ZhCn => "配件·废词条溢价",
            Language::ZhTw => "配件·廢詞條溢價",
            Language::EnUs => "PART · OFF-BUILD",
            Language::RuRu => "ЧАСТЬ · ПЕРЕПЛАТА",
            Language::JaJp => "素材·不要強化割高",
            Language::KoKr => "재료·비핵심 과금",
            Language::DeDe => "TEIL · FEHL-AFFIX",
            Language::FrFr => "PIÈCE · HORS-BUILD",
            Language::EsEs => "PIEZA · SOBREPRECIO",
            Language::PtBr => "PEÇA · FORA-BUILD",
        }
        .to_string(),
    }
}

/// Format quiet single-line save-gold note left of gold readout (`攒钱合 <目标名>` / `Save for <Item>`).
pub fn format_save_gold_note(lang: Language, item_id: &str) -> String {
    let item = item_name_by_id(lang, item_id);
    match lang {
        Language::ZhCn => format!("攒钱合 {item}"),
        Language::ZhTw => format!("存錢合 {item}"),
        Language::EnUs => format!("Save for {item}"),
        Language::RuRu => format!("Копи на {item}"),
        Language::JaJp => format!("{item}用に温存"),
        Language::KoKr => format!("{item} 골드 모으기"),
        Language::DeDe => format!("Sparen für {item}"),
        Language::FrFr => format!("Économiser pour {item}"),
        Language::EsEs => format!("Ahorra para {item}"),
        Language::PtBr => format!("Guarde para {item}"),
    }
}

/// Format 2-round visitor-custody reminder banner (Shifty) in shop overlay.
pub fn format_held_visitor_note(lang: Language, item_id: &str) -> String {
    let item = item_name_by_id(lang, item_id);
    match lang {
        Language::ZhCn => format!("访客代管中：{item}（勿重复买）"),
        Language::ZhTw => format!("訪客代管中：{item}（勿重複買）"),
        Language::EnUs => format!("Visitor holding: {item} (don't rebuy)"),
        Language::RuRu => format!("На хранении: {item} (не покупай заново)"),
        Language::JaJp => format!("預け中: {item}（重複購入注意）"),
        Language::KoKr => format!("보관 중: {item} (중복 구매 주의)"),
        Language::DeDe => format!("Verwahrt: {item} (nicht neu kaufen)"),
        Language::FrFr => format!("En garde : {item} (ne pas racheter)"),
        Language::EsEs => format!("En custodia: {item} (no recompres)"),
        Language::PtBr => format!("Em custódia: {item} (não compre outro)"),
    }
}

/// Format bottom-HUD `+` skill-up pill label without exposing raw hotkey letters (`Q/W/E/R`).
/// Anchored directly above the target skill's `+` button: default recommendation uses
/// `UiKey::OverlaySkillUp`, while custom `skill_prio` adds a leading `★ `.
pub fn format_skill_up_label(
    lang: Language,
    hint: &crate::core::midway::mom_engine::SkillUpHint,
) -> String {
    if hint.is_starred_prio {
        format!("★ {}", tr(lang, UiKey::OverlaySkillUp))
    } else {
        tr(lang, UiKey::OverlaySkillUp).to_string()
    }
}

/// Exhaustive 10-language formatter for `RerollTag` (zero `_` wildcard on `Language`).
pub fn format_reroll_tag(
    lang: Language,
    tag: crate::core::midway::shop::RerollTag,
) -> String {
    use crate::core::midway::shop::RerollTag;
    match tag {
        RerollTag::None => String::new(),
        RerollTag::FreeReroll { free_left } => {
            let base = match lang {
                Language::ZhCn => "免费刷新",
                Language::ZhTw => "免費重新整理",
                Language::EnUs => "FREE REROLL",
                Language::RuRu => "БЕСПЛ. РЕРОЛЛ",
                Language::JaJp => "無料リロール",
                Language::KoKr => "무료 새로고침",
                Language::DeDe => "GRATIS-ROLL",
                Language::FrFr => "RELANCE GRATUITE",
                Language::EsEs => "GRATIS",
                Language::PtBr => "GRÁTIS",
            };
            if free_left > 1 {
                format!("{base} ×{free_left}")
            } else {
                base.to_string()
            }
        }
        RerollTag::PaidReroll { cost, .. } => {
            let base = match lang {
                Language::ZhCn => "刷新",
                Language::ZhTw => "重新整理",
                Language::EnUs => "REROLL",
                Language::RuRu => "ОБНОВИТЬ",
                Language::JaJp => "リロール",
                Language::KoKr => "새로고침",
                Language::DeDe => "NEU WÜRFELN",
                Language::FrFr => "RELANCER",
                Language::EsEs => "ACTUALIZAR",
                Language::PtBr => "ATUALIZAR",
            };
            if cost > 0 {
                format!("{base} {cost}g")
            } else {
                base.to_string()
            }
        }
    }
}

/// Exhaustive 10-language formatter for 3×3 `SocketHintTag` (zero `_` wildcard on `Language`).
pub fn format_socket_hint(
    lang: Language,
    tag: &crate::core::midway::pregame::SocketHintTag,
) -> String {
    use crate::core::midway::augment::UnusableReason;
    use crate::core::midway::pregame::SocketHintTag;
    match tag {
        SocketHintTag::Socket { .. } | SocketHintTag::SocketAny => match lang {
            Language::ZhCn => "镶嵌",
            Language::ZhTw => "鑲嵌",
            Language::EnUs => "SOCKET",
            Language::RuRu => "ВСТАВИТЬ",
            Language::JaJp => "装着",
            Language::KoKr => "장착",
            Language::DeDe => "EINSETZEN",
            Language::FrFr => "INSÉRER",
            Language::EsEs => "INSERTAR",
            Language::PtBr => "INSERIR",
        }
        .to_string(),
        SocketHintTag::ReplaceSocket => match lang {
            Language::ZhCn => "替换",
            Language::ZhTw => "替換",
            Language::EnUs => "REPLACE",
            Language::RuRu => "ЗАМЕНИТЬ",
            Language::JaJp => "置換",
            Language::KoKr => "교체",
            Language::DeDe => "ERSETZEN",
            Language::FrFr => "REMPLACER",
            Language::EsEs => "REEMPLAZAR",
            Language::PtBr => "SUBSTITUIR",
        }
        .to_string(),
        SocketHintTag::InheritTo { final_item_id } => {
            let item = item_name_by_id(lang, final_item_id);
            match lang {
                Language::ZhCn => format!("继承→{item}"),
                Language::ZhTw => format!("繼承→{item}"),
                Language::EnUs => format!("INHERIT → {item}"),
                Language::RuRu => format!("ПЕРЕНОС → {item}"),
                Language::JaJp => format!("継承→{item}"),
                Language::KoKr => format!("계승→{item}"),
                Language::DeDe => format!("VERERBEN → {item}"),
                Language::FrFr => format!("HÉRITER → {item}"),
                Language::EsEs => format!("HEREDAR → {item}"),
                Language::PtBr => format!("HERDAR → {item}"),
            }
        }
        SocketHintTag::CoreLockWeight { is_component } => if *is_component {
            match lang {
                Language::ZhCn => "继承·锁权重",
                Language::ZhTw => "繼承·鎖權重",
                Language::EnUs => "INHERIT · LOCK",
                Language::RuRu => "ПЕРЕНОС · ВЕС",
                Language::JaJp => "継承·重み固定",
                Language::KoKr => "계승·가중치 고정",
                Language::DeDe => "ERBEN · FIXIEREN",
                Language::FrFr => "HÉRITER · VERROU",
                Language::EsEs => "HEREDAR · FIJAR",
                Language::PtBr => "HERDAR · FIXAR",
            }
        } else {
            match lang {
                Language::ZhCn => "核心·锁权重",
                Language::ZhTw => "核心·鎖權重",
                Language::EnUs => "CORE · LOCK",
                Language::RuRu => "ЯДРО · ВЕС",
                Language::JaJp => "核装·重み固定",
                Language::KoKr => "코어·가중치 고정",
                Language::DeDe => "KERN · FIXIEREN",
                Language::FrFr => "CŒUR · VERROU",
                Language::EsEs => "NÚCLEO · FIJAR",
                Language::PtBr => "NÚCLEO · FIXAR",
            }
        }
        .to_string(),
        SocketHintTag::TransitionSellClear => match lang {
            Language::ZhCn => "过渡装·可卖清池",
            Language::ZhTw => "過渡裝·可賣清池",
            Language::EnUs => "TEMP · SELL CLEAR",
            Language::RuRu => "ВРЕМ. · ПРОДАТЬ",
            Language::JaJp => "繋ぎ·売却で浄化",
            Language::KoKr => "임시템·매각 정리",
            Language::DeDe => "ÜBERGANG · VERKAUFEN",
            Language::FrFr => "TEMP · VENDRE",
            Language::EsEs => "TEMP · VENDER",
            Language::PtBr => "TEMP · VENDER",
        }
        .to_string(),
        SocketHintTag::HoldAvoidPollution => match lang {
            Language::ZhCn => "点×暂存·勿污核心池",
            Language::ZhTw => "點×暫存·勿污核心池",
            Language::EnUs => "CLOSE × · KEEP CLEAN",
            Language::RuRu => "ЗАКРЫТЬ × · НЕ ПОРТИТЬ",
            Language::JaJp => "×保管·核枠汚染回避",
            Language::KoKr => "×보류·코어 오염 방지",
            Language::DeDe => "× HALTEN · KERN SCHÜTZEN",
            Language::FrFr => "× GARDER · ÉVITER POLL.",
            Language::EsEs => "× GUARDAR · NO CONTAM.",
            Language::PtBr => "× GUARDAR · NÃO POLUIR",
        }
        .to_string(),
        SocketHintTag::InheritAny => match lang {
            Language::ZhCn => "先装入·继承",
            Language::ZhTw => "先裝入·繼承",
            Language::EnUs => "INHERIT",
            Language::RuRu => "ПЕРЕНОС",
            Language::JaJp => "先装着·継承",
            Language::KoKr => "선장착·계승",
            Language::DeDe => "VERERBEN",
            Language::FrFr => "HÉRITER",
            Language::EsEs => "HEREDAR",
            Language::PtBr => "HERDAR",
        }
        .to_string(),
        SocketHintTag::UpgradeSocket { from_tier } => {
            let next_t = (from_tier + 1).min(4);
            match lang {
                Language::ZhCn => format!("升阶 T{from_tier}→T{next_t}"),
                Language::ZhTw => format!("升階 T{from_tier}→T{next_t}"),
                Language::EnUs => format!("UPGRADE T{from_tier}→T{next_t}"),
                Language::RuRu => format!("УЛУЧШ. T{from_tier}→T{next_t}"),
                Language::JaJp => format!("強化 T{from_tier}→T{next_t}"),
                Language::KoKr => format!("강화 T{from_tier}→T{next_t}"),
                Language::DeDe => format!("UPGRADE T{from_tier}→T{next_t}"),
                Language::FrFr => format!("AMÉLIORER T{from_tier}→T{next_t}"),
                Language::EsEs => format!("MEJORAR T{from_tier}→T{next_t}"),
                Language::PtBr => format!("MELHORAR T{from_tier}→T{next_t}"),
            }
        }
        SocketHintTag::CleanseSocket => match lang {
            Language::ZhCn => "净化诅咒",
            Language::ZhTw => "淨化詛咒",
            Language::EnUs => "CLEANSE",
            Language::RuRu => "ОЧИСТИТЬ",
            Language::JaJp => "呪い浄化",
            Language::KoKr => "저주 정화",
            Language::DeDe => "LÄUTERN",
            Language::FrFr => "PURIFIER",
            Language::EsEs => "PURIFICAR",
            Language::PtBr => "PURIFICAR",
        }
        .to_string(),
        SocketHintTag::NoUpgradeTarget => match lang {
            Language::ZhCn => "无可升词条·点×留存",
            Language::ZhTw => "無可升詞條·點×留存",
            Language::EnUs => "CLOSE × · SAVE TOOL",
            Language::RuRu => "ЗАКРЫТЬ × · СОХРАНИТЬ",
            Language::JaJp => "×保管·強化先なし",
            Language::KoKr => "×보류·강화 대상 없음",
            Language::DeDe => "× HALTEN · WERKZEUG SPAREN",
            Language::FrFr => "× GARDER L'OUTIL",
            Language::EsEs => "× GUARDAR HERRAM.",
            Language::PtBr => "× GUARDAR FERRAM.",
        }
        .to_string(),
        SocketHintTag::NoCleanseTarget => match lang {
            Language::ZhCn => "无诅咒目标·点×留存",
            Language::ZhTw => "無詛咒目標·點×留存",
            Language::EnUs => "CLOSE × · NO CURSE",
            Language::RuRu => "ЗАКРЫТЬ × · НЕТ ПРОКЛ.",
            Language::JaJp => "×保管·呪いなし",
            Language::KoKr => "×보류·저주 없음",
            Language::DeDe => "× HALTEN · KEIN FLUCH",
            Language::FrFr => "× GARDER · PAS DE MALÉD.",
            Language::EsEs => "× GUARDAR · SIN MALD.",
            Language::PtBr => "× GUARDAR · SEM MALD.",
        }
        .to_string(),
        SocketHintTag::HoldFor { item_id } => {
            let item = item_name_by_id(lang, item_id);
            match lang {
                Language::ZhCn => format!("暂存→{item}"),
                Language::ZhTw => format!("暫存→{item}"),
                Language::EnUs => format!("HOLD → {item}"),
                Language::RuRu => format!("ЖДАТЬ → {item}"),
                Language::JaJp => format!("保管→{item}"),
                Language::KoKr => format!("보류→{item}"),
                Language::DeDe => format!("HALTEN → {item}"),
                Language::FrFr => format!("GARDER → {item}"),
                Language::EsEs => format!("GUARDAR → {item}"),
                Language::PtBr => format!("GUARDAR → {item}"),
            }
        }
        SocketHintTag::FullHold | SocketHintTag::Unusable(UnusableReason::NoEmptySocket) => {
            match lang {
                Language::ZhCn => "满槽暂存",
                Language::ZhTw => "滿槽暫存",
                Language::EnUs => "FULL · HOLD",
                Language::RuRu => "НЕТ СЛОТА",
                Language::JaJp => "満枠·保管",
                Language::KoKr => "슬롯만석·보류",
                Language::DeDe => "VOLL · HALTEN",
                Language::FrFr => "PLEIN · GARDER",
                Language::EsEs => "LLENO · GUARDAR",
                Language::PtBr => "CHEIO · GUARDAR",
            }
            .to_string()
        }
        SocketHintTag::Unusable(UnusableReason::EldritchCurse) => match lang {
            Language::ZhCn => "邪异·慎装",
            Language::ZhTw => "邪異·慎裝",
            Language::EnUs => "CURSED",
            Language::RuRu => "ПРОКЛЯТО",
            Language::JaJp => "怪異·注意",
            Language::KoKr => "기괴·주의",
            Language::DeDe => "VERFLUCHT",
            Language::FrFr => "MAUDIT",
            Language::EsEs => "MALDITO",
            Language::PtBr => "AMALDIÇOADO",
        }
        .to_string(),
        SocketHintTag::Unusable(UnusableReason::RequiresShard) => match lang {
            Language::ZhCn => "需魔晶",
            Language::ZhTw => "需魔晶",
            Language::EnUs => "NEEDS SHARD",
            Language::RuRu => "НУЖЕН ШАРД",
            Language::JaJp => "シャード必須",
            Language::KoKr => "파편 필요",
            Language::DeDe => "SPLITTER NÖTIG",
            Language::FrFr => "ÉCLAT REQUIS",
            Language::EsEs => "REQUIERE FRAG.",
            Language::PtBr => "REQUER FRAG.",
        }
        .to_string(),
        SocketHintTag::Unusable(UnusableReason::RequiresScepter) => match lang {
            Language::ZhCn => "需神杖",
            Language::ZhTw => "需神杖",
            Language::EnUs => "NEEDS SCEPTER",
            Language::RuRu => "НУЖЕН СКИПЕТР",
            Language::JaJp => "セプター必須",
            Language::KoKr => "홀 필요",
            Language::DeDe => "ZEPTER NÖTIG",
            Language::FrFr => "SCEPTRE REQUIS",
            Language::EsEs => "REQUIERE CETRO",
            Language::PtBr => "REQUER CETRO",
        }
        .to_string(),
        SocketHintTag::Unusable(UnusableReason::MissingSouvenir) => match lang {
            Language::ZhCn => "缺纪念品",
            Language::ZhTw => "缺紀念品",
            Language::EnUs => "NO SOUVENIR",
            Language::RuRu => "НЕТ СУВЕНИРА",
            Language::JaJp => "記念品なし",
            Language::KoKr => "기념품 없음",
            Language::DeDe => "KEIN SOUVENIR",
            Language::FrFr => "SANS SOUVENIR",
            Language::EsEs => "SIN RECUERDO",
            Language::PtBr => "SEM LEMBRANÇA",
        }
        .to_string(),
        SocketHintTag::Unusable(UnusableReason::OtherHeroOnly) => match lang {
            Language::ZhCn => "非本英雄",
            Language::ZhTw => "非本英雄",
            Language::EnUs => "OTHER HERO",
            Language::RuRu => "ДРУГОЙ ГЕРОЙ",
            Language::JaJp => "他ヒーロー用",
            Language::KoKr => "타 영웅 전용",
            Language::DeDe => "ANDERER HELD",
            Language::FrFr => "AUTRE HÉROS",
            Language::EsEs => "OTRO HÉROE",
            Language::PtBr => "OUTRO HERÓI",
        }
        .to_string(),
        SocketHintTag::Unusable(UnusableReason::UnknownAffix | UnusableReason::NoCompatibleTarget) => {
            match lang {
                Language::ZhCn => "暂不建议",
                Language::ZhTw => "暫不建議",
                Language::EnUs => "SKIP",
                Language::RuRu => "ПРОПУСТИТЬ",
                Language::JaJp => "保留推奨",
                Language::KoKr => "보류 권장",
                Language::DeDe => "ÜBERSPRINGEN",
                Language::FrFr => "PASSER",
                Language::EsEs => "OMITIR",
                Language::PtBr => "PULAR",
            }
            .to_string()
        }
    }
}

/// Exhaustive 10-language prefix for the winning reward card (`首选` / `BEST`).
pub fn format_reward_pick_prefix(lang: Language) -> &'static str {
    match lang {
        Language::ZhCn => "首选",
        Language::ZhTw => "首選",
        Language::EnUs => "BEST",
        Language::RuRu => "ЛУЧШЕЕ",
        Language::JaJp => "最優先",
        Language::KoKr => "최우선",
        Language::DeDe => "BESTE",
        Language::FrFr => "MEILLEUR",
        Language::EsEs => "MEJOR",
        Language::PtBr => "MELHOR",
    }
}

/// Exhaustive 10-language formatter for `RewardBannerTag` (zero `_` wildcard on `Language`).
pub fn format_reward_banner(
    lang: Language,
    tag: crate::core::midway::mom_engine::RewardBannerTag,
) -> String {
    use crate::core::midway::mom_engine::RewardBannerTag;
    match tag {
        RewardBannerTag::Skip => match lang {
            Language::ZhCn => "建议跳过",
            Language::ZhTw => "建議跳過",
            Language::EnUs => "SKIP",
            Language::RuRu => "ПРОПУСТИТЬ",
            Language::JaJp => "スキップ推奨",
            Language::KoKr => "건너뛰기",
            Language::DeDe => "ÜBERSPRINGEN",
            Language::FrFr => "PASSER",
            Language::EsEs => "OMITIR",
            Language::PtBr => "PULAR",
        }
        .to_string(),
    }
}

fn attr_short_label(lang: Language, attr: crate::core::midway::mom_engine::AttrKind) -> &'static str {
    use crate::core::midway::mom_engine::AttrKind;
    let row: [&'static str; 10] = match attr {
        AttrKind::Str => [
            "力量", "力量", "STR", "СИЛ", "筋力", "힘", "STÄ", "FOR", "FUE", "FOR",
        ],
        AttrKind::Agi => [
            "敏捷", "敏捷", "AGI", "ЛОВ", "敏捷", "민첩", "BEW", "AGI", "AGI", "AGI",
        ],
        AttrKind::Int => [
            "智力", "智力", "INT", "ИНТ", "知力", "지능", "INT", "INT", "INT", "INT",
        ],
    };
    lang.pick10(row)
}

/// Exhaustive 10-language formatter for `RewardReasonTag` (zero `_` wildcard on `Language`).
pub fn format_reward_reason(
    lang: Language,
    tag: &crate::core::midway::mom_engine::RewardReasonTag,
) -> String {
    use crate::core::midway::mom_engine::{ClownEffectKind, RewardReasonTag};
    let pick = |row: [&'static str; 10]| lang.pick10(row).to_string();
    match tag {
        RewardReasonTag::None => String::new(),
        RewardReasonTag::PassiveChargeFor { item_id }
        | RewardReasonTag::SynergyTarget { item_id } => {
            format!("→{}", item_name_by_id(lang, item_id))
        }
        RewardReasonTag::InsufficientGold => pick([
            "缺钱", "缺錢", "Low Gold", "Мало золота", "資金不足",
            "골드 부족", "Wenig Gold", "Or insuffisant", "Poco oro", "Pouco ouro",
        ]),
        RewardReasonTag::MissingSouvenir => pick([
            "缺纪念品", "缺紀念品", "No Souvenir", "Нет сувенира", "記念品なし",
            "기념품 없음", "Kein Souvenir", "Sans souvenir", "Sin recuerdo", "Sem lembrança",
        ]),
        RewardReasonTag::LastLifeGuard => pick([
            "仅剩1命禁扣", "僅剩1命禁扣", "1 Life Left", "Осталась 1 жизнь", "残機1・不可",
            "목숨 1개·금지", "Letztes Leben", "1 vie restante", "1 vida restante", "1 vida restante",
        ]),
        RewardReasonTag::TooLateForDiscount => pick([
            "临近终局不值", "臨近終局不值", "Too Late for Discount", "Поздно для скидки", "終盤で割に合わず",
            "후반 할인 비효율", "Zu spät für Rabatt", "Trop tard pour remise", "Tarde para descuento", "Tarde para desconto",
        ]),
        RewardReasonTag::TooLateForCustody => pick([
            "终局无法取回", "終局無法取回", "Too Late to Retrieve", "Не успеть забрать", "終局で回収不可",
            "회수 라운드 부족", "Keine Rückgabe mehr", "Trop tard pour récupérer", "Sin rondas para recuperar", "Sem rodadas para retirar",
        ]),
        RewardReasonTag::AlreadyOwnedPermanent => pick([
            "已有永久", "已有永久", "Already Owned", "Уже есть", "永久所持済",
            "영구 보유 중", "Bereits dauerhaft", "Déjà permanent", "Ya permanente", "Já permanente",
        ]),
        RewardReasonTag::EmptyBag => pick([
            "包内无可用装备", "包內無可用裝備", "No Eligible Item", "Нет подходящего предмета", "対象装備なし",
            "대상 장비 없음", "Kein geeignetes Item", "Aucun objet éligible", "Sin objeto válido", "Sem item elegível",
        ]),
        RewardReasonTag::AllCoreItems => pick([
            "包内均为核心装", "包內均為核心裝", "All Core Items", "Только ключевые", "全てコア装備",
            "모두 핵심 장비", "Nur Kern-Items", "Uniquement objets clés", "Todo es equipo clave", "Apenas itens principais",
        ]),
        RewardReasonTag::NoOpenSockets => pick([
            "无多孔空槽装备", "無多孔空槽裝備", "No Empty Sockets", "Нет пустых слотов", "空きスロットなし",
            "빈 소켓 장비 없음", "Keine freien Sockel", "Aucun emplacement libre", "Sin ranuras vacías", "Sem espaços vazios",
        ]),
        RewardReasonTag::SampleCount(n) => match lang {
            Language::ZhCn | Language::ZhTw => format!("{n}局"),
            Language::EnUs => format!("{n} games"),
            Language::RuRu => format!("{n} игр"),
            Language::JaJp => format!("{n}戦"),
            Language::KoKr => format!("{n}판"),
            Language::DeDe => format!("{n} Spiele"),
            Language::FrFr => format!("{n} parties"),
            Language::EsEs | Language::PtBr => format!("{n} part."),
        },
        RewardReasonTag::CostsOneMaxLife => pick([
            "消耗1点生命上限", "消耗1點生命上限", "Costs 1 Max Life", "-1 макс. жизнь", "最大残機-1",
            "최대 목숨 1 소모", "Kostet 1 max. Leben", "Coûte 1 vie max", "Cuesta 1 vida máx.", "Custa 1 vida máx.",
        ]),
        RewardReasonTag::DiscountCostsLife => pick([
            "-10%商店价 · 扣1命", "-10%商店價 · 扣1命", "-10% Shop · -1 Life", "-10% магазин · -1 жизнь", "店-10%・残機-1",
            "상점 -10% · 목숨 -1", "-10% Shop · -1 Leben", "-10% boutique · -1 vie", "-10% tienda · -1 vida", "-10% loja · -1 vida",
        ]),
        RewardReasonTag::CustodyGoodAugments => pick([
            "需带强力强化 · 暂存2回合", "需帶強力強化 · 暫存2回合", "Good Aug Item (2 Rds)", "Сильное усил. (2 раунда)", "良強化装備(2R預け)",
            "좋은 강화 장비(2R 보관)", "Gutes Aug-Item (2 Rd.)", "Bon objet (garde 2 tr.)", "Objeto fuerte (2 rondas)", "Item forte (guarda 2 rd.)",
        ]),
        RewardReasonTag::InstantDuplicateAugment => pick([
            "当场复制强力强化", "當場複製強力強化", "Instant Aug Copy", "Мгновенная копия усил.", "強化を即時複製",
            "강화 즉시 복제", "Sofort-Verst.-Kopie", "Copie d'amél. immédiate", "Copia instant. de mejora", "Cópia instant. de melhora",
        ]),
        RewardReasonTag::CustodyEmptySockets => pick([
            "需多孔空槽 · 暂存2回合", "需多孔空槽 · 暫存2回合", "Empty-Socket Item (2 Rds)", "Пустые слоты (2 раунда)", "空き孔装備(2R預け)",
            "빈 소켓 장비(2R 보관)", "Leere Sockel (2 Rd.)", "Emplacements vides (2 tr.)", "Ranuras vacías (2 rondas)", "Espaços vazios (2 rd.)",
        ]),
        RewardReasonTag::LowLivesCustodyRisk => pick([
            "残命寄存风险高", "殘命寄存風險高", "Risky at 1 Life", "Рискованно с 1 жизнью", "残機1は預け危険",
            "목숨 1개 보관 위험", "Riskant bei 1 Leben", "Risqué à 1 vie", "Riesgoso con 1 vida", "Arriscado com 1 vida",
        ]),
        RewardReasonTag::RerollWeakAugments => pick([
            "重随冷门强化装备", "重隨冷門強化裝備", "Reroll Weak Augments", "Переролл слабых усил.", "弱い強化を再抽選",
            "비주류 강화 재조정", "Schwache Augs neu würfeln", "Relancer faibles amélior.", "Reajustar mejoras débiles", "Rerrolar melhorias fracas",
        ]),
        RewardReasonTag::ScrapNonCoreOnly => pick([
            "仅报废非核心闲置件", "僅報廢非核心閒置件", "Scrap Idle Non-Core Only", "Только лишний предмет", "非コア余剰装備のみ",
            "비핵심 잉여 장비만", "Nur Neben-Item zerlegen", "Recycler objet secondaire", "Solo objeto prescindible", "Apenas item secundário",
        ]),
        RewardReasonTag::ScrapTargetItem { item_id } => {
            format!("→{}", item_name_by_id(lang, item_id))
        }
        RewardReasonTag::GiveIdleItem => pick([
            "仅交闲置非核心装", "僅交閒置非核心裝", "Offer Idle Non-Core Item", "Отдайте лишний предмет", "非コア余剰装備のみ",
            "비핵심 잉여 장비 제출", "Nur Neben-Item geben", "Offrir objet secondaire", "Dar objeto secundario", "Entregar item secundário",
        ]),
        RewardReasonTag::GiveTargetItem { item_id } => {
            format!("→{}", item_name_by_id(lang, item_id))
        }
        RewardReasonTag::CollectCustodyItem => pick([
            "取回寄存装备", "取回寄存裝備", "Collect Stored Item", "Забрать предмет", "預けた装備を回収",
            "보관 장비 수령", "Item abholen", "Récupérer l'objet", "Recoger objeto", "Retirar item",
        ]),
        RewardReasonTag::UpgradeAugmentRarity => pick([
            "升级强化稀有度", "升級強化稀有度", "+1 Augment Tier", "+1 редкость", "強化レア度+1",
            "강화 등급 +1", "+1 Augment-Stufe", "+1 rareté", "+1 rareza", "+1 raridade",
        ]),
        RewardReasonTag::CleanseCurse => pick([
            "净化邪异诅咒", "淨化邪異詛咒", "Cleanse Curse", "Снять проклятие", "邪異の呪い浄化",
            "기괴한 저주 정화", "Fluch reinigen", "Purifier fléau", "Purificar maldición", "Purificar maldição",
        ]),
        RewardReasonTag::CleanseWeakness => pick([
            "移除邪异弱点", "移除邪異弱點", "Remove Weakness", "Убрать слабость", "邪異の弱点除去",
            "기괴한 약점 제거", "Schwäche entfernen", "Retirer faiblesse", "Quitar debilidad", "Remover fraqueza",
        ]),
        RewardReasonTag::RandomAugmentOption => pick([
            "随机获取强化", "隨機獲取強化", "Gain Random Augment", "Случайное усиление", "ランダム強化獲得",
            "무작위 강화 획득", "Zufälliges Augment", "Amélioration aléatoire", "Mejora aleatoria", "Melhoria aleatória",
        ]),
        RewardReasonTag::RandomSouvenirOption => pick([
            "随机纪念品", "隨機紀念品", "Random Souvenir", "Случайный сувенир", "ランダム記念品",
            "무작위 기념품", "Zufälliges Souvenir", "Souvenir aléatoire", "Recuerdo aleatorio", "Lembrança aleatória",
        ]),
        RewardReasonTag::FortunaHighEv => pick([
            "期望高于稳妥", "期望高於穩妥", "Higher Avg Gold", "Выгоднее надёжного", "期待値が高い",
            "기대 골드 높음", "Höherer Gold-Schnitt", "Meilleur gain moyen", "Mayor oro esperado", "Maior ouro médio",
        ]),
        RewardReasonTag::EggTeamGold => pick([
            "降治疗换全队金币", "降治療換全隊金幣", "-Heal for Team Gold", "Меньше хила за золото", "回復減・全員金獲得",
            "치유감소·팀 골드", "Weniger Heilung für Gold", "Moins de soin, or d'équipe", "Menos cura, oro grupal", "Menos cura, ouro do time",
        ]),
        RewardReasonTag::EggCashOut => pick([
            "立即兑现全队金币", "立即兌現全隊金幣", "Team Gold Now", "Золото команде сейчас", "今すぐ全員に金",
            "즉시 팀 골드 획득", "Team-Gold sofort", "Or d'équipe immédiat", "Oro grupal ahora", "Ouro do time agora",
        ]),
        RewardReasonTag::EggDoubleRisk => pick([
            "未碎翻倍 · 碎则归零", "未碎翻倍 · 碎則歸零", "2× Gold or Lose Egg", "×2 золото или потеря", "成功で倍・破損で0",
            "성공 시 2배·파손 시 0", "2× Gold oder Verlust", "Or ×2 ou tout perdre", "×2 oro o perderlo", "2× ouro ou perder",
        ]),
        RewardReasonTag::GoldForBuild => pick([
            "稳定补出装经济", "穩定補出裝經濟", "Safe Build Gold", "Надёжное золото", "堅実に装備資金",
            "안정적 장비 골드", "Sicheres Build-Gold", "Or sûr pour l'équipement", "Oro seguro para equipo", "Ouro seguro para build",
        ]),
        RewardReasonTag::ClownTradeoff(effect) => match effect {
            ClownEffectKind::TubbyGrow => pick([
                "+25%生命 / -15移速", "+25%生命 / -15移速", "+25% HP / -15 MS", "+25% HP / -15 ск.", "+25%HP / -15移動",
                "+25%체력 / -15이속", "+25% LP / -15 Tempo", "+25% PV / -15 Vit.", "+25% Vida / -15 Vel.", "+25% Vida / -15 Vel.",
            ]),
            ClownEffectKind::TubbyShrink => pick([
                "+65移速 / -10%生命", "+65移速 / -10%生命", "+65 MS / -10% HP", "+65 ск. / -10% HP", "+65移動 / -10%HP",
                "+65이속 / -10%체력", "+65 Tempo / -10% LP", "+65 Vit. / -10% PV", "+65 Vel. / -10% Vida", "+65 Vel. / -10% Vida",
            ]),
            ClownEffectKind::KeenoCdr => pick([
                "+9%冷却缩减 / -30范围", "+9%冷卻縮減 / -30範圍", "+9% Cooldown Reduction / -30 AoE", "+9% снижение перезарядки / -30 радиус", "+9%クールダウン短縮 / -30範囲",
                "+9%쿨다운 감소 / -30범위", "+9% Abklingzeit-Reduktion / -30 Fläche", "+9% Réduction de recharge / -30 Zone", "+9% Reducción de recarga / -30 Área", "+9% Redução de recarga / -30 Área",
            ]),
            ClownEffectKind::KeenoAoe => pick([
                "+65范围 / -8%冷却缩减", "+65範圍 / -8%冷卻縮減", "+65 AoE / -8% Cooldown Reduction", "+65 радиус / -8% снижение перезарядки", "+65範囲 / -8%クールダウン短縮",
                "+65범위 / -8%쿨다운 감소", "+65 Fläche / -8% Abklingzeit-Reduktion", "+65 Zone / -8% Réduction de recharge", "+65 Área / -8% Reducción de recarga", "+65 Área / -8% Redução de recarga",
            ]),
            ClownEffectKind::BashyGlassCannon => pick([
                "+10%输出 / +10%承伤", "+10%輸出 / +10%承傷", "+10% Dmg / +10% Taken", "+10% урон / +10% по себе", "+10%与ダメ / +10%被ダメ",
                "+10%피해 / +10%받는피해", "+10% Schaden / +10% erl.", "+10% Dégâts / +10% subis", "+10% Daño / +10% recib.", "+10% Dano / +10% receb.",
            ]),
            ClownEffectKind::ZappySpellAmp => pick([
                "+8%技能增强", "+8%技能增強", "+8% Spell Amp", "+8% к заклинаниям", "+8%魔法増幅",
                "+8%주문 증폭", "+8% Zauberschaden", "+8% Dégâts des sorts", "+8% Amplif. hechizos", "+8% Amplif. magias",
            ]),
            ClownEffectKind::ZappyMagicRes => pick([
                "+15%魔法抗性", "+15%魔法抗性", "+15% Magic Res", "+15% сопр. магии", "+15%魔法耐性",
                "+15%마법 저항", "+15% Magieresistenz", "+15% Rés. magique", "+15% Res. mágica", "+15% Res. mágica",
            ]),
            ClownEffectKind::SplashySwap {
                is_plunge,
                gain,
                lose,
            } => {
                let (g_val, l_val) = if *is_plunge { (30, 20) } else { (10, 5) };
                format!(
                    "+{g_val}{} / -{l_val}{}",
                    attr_short_label(lang, *gain),
                    attr_short_label(lang, *lose)
                )
            }
        },
    }
}

/// Exhaustive 10-language formatter for visitor item custody banner (`访客寄存 · {item}`).
pub fn format_visitor_custody(lang: Language, item_id: &str) -> String {
    format!(
        "{} · {}",
        tr(lang, UiKey::OverlayVisitorCustody),
        item_name_by_id(lang, item_id)
    )
}

/// Official Valve localized visitor name (single source of truth across all 17 Midway visitors + DoorPrize).
pub fn visitor_name(lang: Language, npc: &str) -> &'static str {
    let row: [&'static str; 10] = match npc {
        "DoorPrize" | "Door Prize" => [
            "开局纪念品", "開局紀念品", "Door Prize", "Стартовый приз", "開幕記念品",
            "시작 기념품", "Startgeschenk", "Prix d'entrée", "Premio inicial", "Prêmio inicial",
        ],
        "Crumpy" | "SouvenirDealer" => [
            "炸毛怪", "炸毛怪", "Crumpy", "Крампи", "クランピー",
            "크럼피", "Crumpy", "Crumpy", "Crumpy", "Crumpy",
        ],
        "Pogo" | "ScrollDealer" => [
            "波戈", "波戈", "Pogo", "Пого", "ポゴ",
            "포고", "Pogo", "Pogo", "Pogo", "Pogo",
        ],
        "Asmodeal" | "LifeBroker" | "Life Broker" => [
            "阿斯摩蒂尔", "阿斯摩蒂爾", "Asmodeal", "Асмодил", "アスモディール",
            "아스모딜", "Asmodeal", "Asmodeal", "Asmodeal", "Asmodeal",
        ],
        "Doozy" => [
            "超绝蛙", "超絕蛙", "Doozy", "Дузи", "ドゥージー",
            "두지", "Doozy", "Doozy", "Doozy", "Doozy",
        ],
        "Ditto" | "Copycat" => [
            "复印哥", "複印哥", "Ditto", "Дитто", "ディット",
            "디토", "Ditto", "Ditto", "Ditto", "Ditto",
        ],
        "Shifty" | "AugmentSmith" => [
            "老滑头", "老滑頭", "Shifty", "Шифти", "シフティ",
            "시프티", "Shifty", "Shifty", "Shifty", "Shifty",
        ],
        "Smitty" | "AugmentTuner" | "Old Iron" | "Iron" => [
            "老铁", "老鐵", "Smitty", "Смитти", "スミッティ",
            "스미티", "Smitty", "Smitty", "Smitty", "Smitty",
        ],
        "Recycleseus" | "Scrappy" => [
            "破烂王", "破爛王", "Recycleseus", "Утильсей", "リサイクレウス",
            "리사이클레우스", "Recycleseus", "Recycleseus", "Recycleseus", "Recycleseus",
        ],
        "Fortuna" | "OgreMagi" => [
            "福尔图娜", "福爾圖娜", "Fortuna", "Фортуна", "フォルトゥナ",
            "포르투나", "Fortuna", "Fortuna", "Fortuna", "Fortuna",
        ],
        "Eggmund" | "EggKeeper" | "Egg" => [
            "蛋叔", "蛋叔", "Eggmund", "Яйцмунд", "エッグムンド",
            "에그문드", "Eggmund", "Eggmund", "Eggmund", "Eggmund",
        ],
        "Rubick" => [
            "拉比克", "拉比克", "Rubick", "Рубик", "ルービック",
            "루빅", "Rubick", "Rubick", "Rubick", "Rubick",
        ],
        "Bashy" => [
            "斯小达", "斯小達", "Bashy", "Бэши", "バッシー",
            "배시", "Bashy", "Bashy", "Bashy", "Bashy",
        ],
        "Keeno" | "Tonko" => [
            "憨包", "憨包", "Keeno", "Кино", "キーノ",
            "키노", "Keeno", "Keeno", "Keeno", "Keeno",
        ],
        "Tubby" => [
            "肥仔", "肥仔", "Tubby", "Табби", "タビー",
            "터비", "Tubby", "Tubby", "Tubby", "Tubby",
        ],
        "Splashy" => [
            "斯小拉", "斯小拉", "Splashy", "Сплэши", "スプラッシー",
            "스플래시", "Splashy", "Splashy", "Splashy", "Splashy",
        ],
        "Zappy" => [
            "闪闪", "閃閃", "Zappy", "Заппи", "ザッピー",
            "재피", "Zappy", "Zappy", "Zappy", "Zappy",
        ],
        _ => [
            "访客事件", "訪客事件", "Visitor", "Гость", "訪問者",
            "방문객", "Besucher", "Visiteur", "Visitante", "Visitante",
        ],
    };
    lang.pick10(row)
}

/// Official localized visitor option label across all 17 visitors & 10 languages
/// (zero fallback to `"Visitor Option"`, zero raw IDs, zero Pogo "Buy" mistranslations,
/// zero Asmodeal `"金色"` mistranslation, exact direction for all 12 Splashy swaps).
pub fn visitor_option_name(lang: Language, option: &str) -> String {
    let raw_low = option.trim().to_ascii_lowercase();
    // 1. Dynamic exact direction for all 12 Splashy attribute swaps (short or full affix ID)
    if let Some((is_plunge, g, l)) = crate::core::midway::data::parse_splashy_swap(&raw_low) {
        use crate::core::midway::mom_engine::AttrKind;
        if let (Some(gain), Some(lose)) = (AttrKind::from_str_code(g), AttrKind::from_str_code(l)) {
            let prefix = if is_plunge {
                lang.pick10([
                    "深潜", "深潛", "Plunge", "Нырок", "ダイブ",
                    "잠수", "Tieftauch", "Plongeon", "Inmersión", "Mergulho",
                ])
            } else {
                lang.pick10([
                    "浅溅", "淺濺", "Splash", "Всплеск", "スプラッシュ",
                    "물보라", "Platscher", "Éclaboussure", "Salpicón", "Respingo",
                ])
            };
            return format!(
                "{prefix} +{} / -{}",
                attr_short_label(lang, gain),
                attr_short_label(lang, lose)
            );
        }
    }

    // 2. Check souvenir catalog first
    let short = raw_low
        .strip_prefix("item_dark_carnival_relic_")
        .unwrap_or(&raw_low);
    if let Some(arr) = catalog().souvenirs.get(short) {
        return arr[lang.index()].clone();
    }
    // 3. Check item catalog (covers Asmodeal items & Unwavering Condition)
    let key = canonical_item_key(short);
    if let Some(arr) = catalog().items.get(key) {
        return arr[lang.index()].clone();
    }
    // 4. Normalize EventNPC affix prefixes to canonical action keys
    let action_key = short
        .strip_prefix("item_dark_carnival_affix_event_npc_")
        .map(|rest| {
            rest.strip_prefix("tiny_")
                .or_else(|| rest.strip_prefix("tonko_"))
                .or_else(|| rest.strip_prefix("zappy_"))
                .or_else(|| {
                    if rest == "life_broker_shop_discount" {
                        Some("trade_shop_discount")
                    } else {
                        rest.strip_prefix("life_broker_")
                    }
                })
                .unwrap_or(rest)
        })
        .unwrap_or(short);

    // 5. Complete exhaustive table of all visitor actions & clown affixes across all 10 languages
    let row: [&'static str; 10] = match action_key {
        // Pogo (ScrollDealer) — FREE 3-pick, zero "Buy / 购买" mistranslation!
        "buy" => [
            "强化升级工具", "強化升級工具", "Augment Upgrader", "Улучшение усилений", "強化アップグレーダー",
            "강화 업그레이드 도구", "Augment-Verbesserer", "Améliorateur d'augment", "Mejorador de mejora", "Aprimorador de melhoria",
        ],
        "buy_cleanse_tool" => [
            "强化净化工具", "強化淨化工具", "Augment Cleanser", "Очищение усилений", "強化浄化ツール",
            "강화 정화 도구", "Augment-Reiniger", "Purificateur d'augment", "Purificador de mejora", "Purificador de melhoria",
        ],
        "random_affix" => [
            "随机强化", "隨機強化", "Random Augment", "Случайное усиление", "ランダム強化",
            "무작위 강화", "Zufälliges Augment", "Amélioration aléatoire", "Mejora aleatoria", "Melhoria aleatória",
        ],
        // Crumpy / Door Prize
        "buy_second" => [
            "第二件纪念品", "第二件紀念品", "Second Souvenir", "Второй сувенир", "2つ目の記念品",
            "두 번째 기념품", "Zweites Souvenir", "Second souvenir", "Segundo recuerdo", "Segunda lembrança",
        ],
        "augment" | "souvenir_augment" => [
            "纪念品强化", "紀念品強化", "Souvenir Augment", "Усиление сувенира", "記念品強化",
            "기념품 강화", "Souvenir-Augment", "Amélioration de souvenir", "Mejora de recuerdo", "Melhoria de lembrança",
        ],
        "random_souvenir" => [
            "随机纪念品", "隨機紀念品", "Random Souvenir", "Случайный сувенир", "ランダム記念品",
            "무작위 기념품", "Zufälliges Souvenir", "Souvenir aléatoire", "Recuerdo aleatorio", "Lembrança aleatória",
        ],
        // Service visitors: Ditto / Shifty / Smitty / Recycleseus
        "duplicate" => [
            "复制强化", "複製強化", "Duplicate Augment", "Дублировать усиление", "強化を複製",
            "강화 복제", "Augment duplizieren", "Dupliquer l'amélioration", "Duplicar mejora", "Duplicar melhoria",
        ],
        "fill" => [
            "填满强化镶孔", "填滿強化鑲孔", "Fill Augment Slots", "Заполнить слоты", "強化スロットを埋める",
            "강화 소켓 채우기", "Augment-Sockel füllen", "Remplir les emplacements", "Llenar ranuras", "Preencher espaços",
        ],
        "collect" => [
            "取回物品", "取回物品", "Collect Item", "Забрать предмет", "装備を受け取る",
            "장비 수령", "Item abholen", "Récupérer l'objet", "Recoger objeto", "Retirar item",
        ],
        "nothing_to_collect" | "leave" | "decline_egg" => [
            "离开", "離開", "Leave", "Уйти", "立ち去る",
            "떠나기", "Gehen", "Partir", "Salir", "Sair",
        ],
        "reroll" => [
            "调整强化", "調整強化", "Tune Augments", "Настроить усиления", "強化を調整",
            "강화 조정", "Augmente abstimmen", "Ajuster les améliorations", "Ajustar mejoras", "Ajustar melhorias",
        ],
        "scrap" => [
            "报废物品", "報廢物品", "Scrap Item", "Разобрать предмет", "装備を廃棄",
            "장비 분해", "Item zerlegen", "Recycler l'objet", "Desguazar objeto", "Sucatear item",
        ],
        // Doozy
        "charge" | "item_extra_charge" => [
            "+1 物品充能强化", "+1 物品充能強化", "+1 Item Charge", "+1 заряд предмета", "アイテムチャージ+1",
            "아이템 충전 +1", "+1 Item-Aufladung", "+1 charge d'objet", "+1 carga de objeto", "+1 carga de item",
        ],
        "amplifier" | "universal_amplifier" => [
            "强化增幅", "強化增幅", "Augment Amplifier", "Усилитель усилений", "強化増幅",
            "강화 증폭", "Augment-Verstärker", "Amplificateur d'augment", "Amplificador de mejora", "Amplificador de melhoria",
        ],
        // Asmodeal (LifeBroker) — NEVER "金色"!
        "trade_gold" => [
            "换取金币", "換取金幣", "Trade for Gold", "Обменять на золото", "ゴールドに交換",
            "골드로 교환", "Gegen Gold tauschen", "Échanger contre de l'or", "Cambiar por oro", "Trocar por ouro",
        ],
        "hexed" | "trade_shop_discount" => [
            "诅咒特价强化", "詛咒特價強化", "Hexed Bargain", "Проклятая скидка", "呪いの特価強化",
            "저주받은 특가 강화", "Verfluchtes Schnäppchen", "Aubaine maudite", "Ganga maldita", "Pechincha amaldiçoada",
        ],
        "trade_unwavering_condition" => [
            "坚毅之件", "堅毅之件", "Unwavering Condition", "Непоколебимость", "揺るぎない条件",
            "흔들리지 않는 조건", "Unerschütterlich", "Condition inébranlable", "Condición firme", "Condição inabalável",
        ],
        // Rubick
        "give_item" => [
            "献祭物品", "獻祭物品", "Offer an Item", "Предложить предмет", "装備を差し出す",
            "장비 바치기", "Item anbieten", "Offrir un objet", "Ofrecer un objeto", "Oferecer um item",
        ],
        "buy_item_dark_carnival_tome_of_aghanim" => [
            "购买阿哈利姆之书", "購買阿哈利姆之書", "Purchase the Tome", "Купить том Аганима", "アガニムの書を購入",
            "아가님의 서 구매", "Foliant kaufen", "Acheter le tome", "Comprar el tomo", "Comprar o tomo",
        ],
        "buy_item_dark_carnival_scroll_of_aghanim" => [
            "购买阿哈利姆卷轴", "購買阿哈利姆卷軸", "Purchase the Scroll", "Купить свиток Аганима", "アガニムの巻物を購入",
            "아가님의 주문서 구매", "Schriftrolle kaufen", "Acheter le parchemin", "Comprar el pergamino", "Comprar o pergaminho",
        ],
        // Eggmund (EggKeeper)
        "take_egg" => [
            "拿走蛋", "拿走蛋", "Take the Egg", "Взять яйцо", "卵を取る",
            "알 가져가기", "Ei nehmen", "Prendre l'œuf", "Tomar el huevo", "Pegar o ovo",
        ],
        "turn_in_egg" => [
            "交出蛋", "交出蛋", "Turn In the Egg", "Сдать яйцо", "卵を渡す",
            "알 반납", "Ei abgeben", "Rendre l'œuf", "Entregar el huevo", "Entregar o ovo",
        ],
        "double_or_nothing" => [
            "翻倍或零蛋", "翻倍或零蛋", "Double or Nothing", "Всё или ничего", "ダブル・オア・ナッシング",
            "모 아니면 도", "Alles oder nichts", "Quitte ou double", "Doble o nada", "Dobro ou nada",
        ],
        // Fortuna (OgreMagi)
        "random_gold" => [
            "搏一搏宝箱", "搏一搏寶箱", "Reach for the Chest", "Открыть сундук", "宝箱に手を伸ばす",
            "보물상자 도전", "Nach der Truhe greifen", "Tenter le coffre", "Abrir el cofre", "Arriscar o baú",
        ],
        "gain" => [
            "稳妥选项", "穩妥選項", "Safe Option", "Надёжный вариант", "堅実な選択",
            "안전한 선택", "Sichere Wahl", "Option sûre", "Opción segura", "Opção segura",
        ],
        // 5 Clowns (Tubby / Keeno / Bashy / Zappy + Take the Gold)
        "gold" => [
            "拿走金钱", "拿走金錢", "Take the Gold", "Взять золото", "ゴールドを受け取る",
            "골드 받기", "Gold nehmen", "Prendre l'or", "Tomar el oro", "Pegar o ouro",
        ],
        "grow" => [
            "长大强化", "長大強化", "Grow Augment", "Усиление роста", "巨大化強化",
            "거대화 강화", "Wachstums-Augment", "Amélioration Croissance", "Mejora de crecimiento", "Melhoria Crescer",
        ],
        "shrink" => [
            "缩小强化", "縮小強化", "Shrink Augment", "Усиление сжатия", "縮小化強化",
            "축소화 강화", "Schrumpf-Augment", "Amélioration Rétrécissement", "Mejora de encogimiento", "Melhoria Encolher",
        ],
        "cooldown_reduction" => [
            "冷却时间减少强化", "冷卻時間減少強化", "Cooldown Reduction", "Снижение перезарядки", "クールダウン短縮",
            "쿨다운 감소 강화", "Abklingzeit-Reduktion", "Réduction des temps", "Reducción de recarga", "Redução de recarga",
        ],
        "aoe_bonus" => [
            "作用范围强化", "作用範圍強化", "Area of Effect", "Радиус действия", "効果範囲強化",
            "효과 범위 강화", "Wirkungsbereich", "Zone d'effet", "Área de efecto", "Área de efeito",
        ],
        "glass_cannon" => [
            "玻璃大炮强化", "玻璃大砲強化", "Glass Cannon", "Стеклянная пушка", "グラスキャノン",
            "유리 대포 강화", "Glaskanone", "Canon de verre", "Cañón de cristal", "Canhão de vidro",
        ],
        "spell_amp" => [
            "技能增强强化", "技能增強強化", "Spell Amplification", "Усиление заклинаний", "魔法増幅強化",
            "주문 증폭 강화", "Zauberverstärkung", "Amplification des sorts", "Amplificación de hechizos", "Amplificação mágica",
        ],
        "magic_resistance" => [
            "魔法抗性强化", "魔法抗性強化", "Magic Resistance", "Сопротивление магии", "魔法耐性強化",
            "마법 저항 강화", "Magieresistenz", "Résistance magique", "Resistencia mágica", "Resistência mágica",
        ],
        _ => [
            "访客选项", "訪客選項", "Visitor Option", "Выбор гостя", "訪問者の選択肢",
            "방문객 선택지", "Besucher-Option", "Option du visiteur", "Opción de visitante", "Opção do visitante",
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

pub fn perk_tree_48_title(lang: Language) -> &'static str {
    match lang {
        Language::ZhCn => "难 6 升级树 (48点)",
        Language::ZhTw => "難 6 升級樹 (48點)",
        _ => "Difficulty 6 Upgrade Tree (48 pts)",
    }
}

pub fn perk_tree_48_subtitle(lang: Language) -> &'static str {
    match lang {
        Language::ZhCn => "8 行加点方案 · 金框为 4/8 列节点",
        Language::ZhTw => "8 行加點方案 · 金框為 4/8 列節點",
        _ => "8-Row Upgrade Plan · Gold = Col 4/8 Milestones",
    }
}

pub fn perk_tree_row_name(lang: Language, row: usize) -> &'static str {
    const ZH_CN: [&str; 8] = ["强化", "相关资源", "进攻", "技能", "生存", "商店", "折扣", "运气"];
    const ZH_TW: [&str; 8] = ["強化", "相關資源", "進攻", "技能", "生存", "商店", "折扣", "運氣"];
    const EN: [&str; 8] = [
        "Power",
        "Resources",
        "Attack",
        "Spells",
        "Survival",
        "Shop",
        "Discounts",
        "Fortune",
    ];
    let idx = row.min(7);
    match lang {
        Language::ZhCn => ZH_CN[idx],
        Language::ZhTw => ZH_TW[idx],
        _ => EN[idx],
    }
}

pub fn perk_tree_milestone_hint(lang: Language, row: usize, is_col8: bool) -> &'static str {
    const ZH_CN: [(&str, &str); 8] = [
        ("初始强化", "稀有升级"),
        ("+1初始命", "+1命上限"),
        ("攻距提升", "8%物吸"),
        ("冷却缩减", "8%法吸"),
        ("双抗移速", "闪避抗秒"),
        ("免费刷新", "+1商店槽"),
        ("商店折扣", "买命折扣"),
        ("2x传说率", "额外组件"),
    ];
    const ZH_TW: [(&str, &str); 8] = [
        ("初始強化", "稀有升級"),
        ("+1初始命", "+1命上限"),
        ("攻距提升", "8%物吸"),
        ("冷卻縮減", "8%法吸"),
        ("雙抗移速", "閃避抗秒"),
        ("免費刷新", "+1商店槽"),
        ("商店折扣", "買命折扣"),
        ("2x傳說率", "額外組件"),
    ];
    const EN: [(&str, &str); 8] = [
        ("Start Aug", "Rarity+"),
        ("+1 Life", "+1 MaxLife"),
        ("Atk Range", "8% PhysLS"),
        ("CDR / AoE", "8% SpellLS"),
        ("Armor/MR", "Evasion"),
        ("Free Roll", "+1 Slot"),
        ("Shop Disc", "Life Disc"),
        ("2x Leg%", "Extra Comp"),
    ];
    let pair = match lang {
        Language::ZhCn => ZH_CN[row.min(7)],
        Language::ZhTw => ZH_TW[row.min(7)],
        _ => EN[row.min(7)],
    };
    if is_col8 { pair.1 } else { pair.0 }
}

pub fn dynamic_flex_title(lang: Language) -> &'static str {
    match lang {
        Language::ZhCn => "5–6 号灵活生存槽",
        Language::ZhTw => "5–6 號靈活生存槽",
        _ => "Flex Slots 5–6",
    }
}

pub fn dynamic_flex_trigger_badge(lang: Language, low_life: bool) -> &'static str {
    match (lang, low_life) {
        (Language::ZhCn, true) => "低命防秒触发",
        (Language::ZhTw, true) => "低命防秒觸發",
        (_, true) => "Low-Life Anti-Burst",
        (Language::ZhCn, false) => "脆皮生存核心",
        (Language::ZhTw, false) => "脆皮生存核心",
        (_, false) => "Glass-Cannon Sustain",
    }
}

pub fn dynamic_flex_early_tempo_prefix(lang: Language) -> &'static str {
    match lang {
        Language::ZhCn => "R1–5 过渡:",
        Language::ZhTw => "R1–5 過渡:",
        _ => "R1–5 Tempo:",
    }
}

pub fn endgame_six_slotted_title(lang: Language, owned_slots: usize) -> String {
    match lang {
        Language::ZhCn => format!("终局六神装 · 镶嵌与升级 ({owned_slots}/6)"),
        Language::ZhTw => format!("終局六神裝 · 鑲嵌與升級 ({owned_slots}/6)"),
        _ => format!("Endgame 6-Slotted · Socket & Upgrade ({owned_slots}/6)"),
    }
}

pub fn endgame_life_priority_label(
    lang: Language,
    lives: i32,
    life_risk_pp: f32,
    is_pre_boss: bool,
) -> (String, bool) {
    if lives <= 1 || life_risk_pp >= 14.0 {
        let s = match lang {
            Language::ZhCn => format!("优先买命 (余{lives}命 · 血线吃紧)"),
            Language::ZhTw => format!("優先買命 (餘{lives}命 · 血線吃緊)"),
            _ => format!("Buy Life First ({lives} left · low lives)"),
        };
        (s, true)
    } else if lives == 2 && is_pre_boss {
        let s = match lang {
            Language::ZhCn => "Boss 前补 1 命 · 余钱升镶嵌".to_string(),
            Language::ZhTw => "Boss 前補 1 命 · 餘錢升鑲嵌".to_string(),
            _ => "Pre-Boss +1 Life · Then Socket/Upgrade".to_string(),
        };
        (s, false)
    } else {
        let s = match lang {
            Language::ZhCn => format!("血线安全 ({lives}命) · 全力镶嵌/升级器"),
            Language::ZhTw => format!("血線安全 ({lives}命) · 全力鑲嵌/升級器"),
            _ => format!("Lives Safe ({lives}L) · Max Sockets & Upgrader"),
        };
        (s, false)
    }
}

pub fn endgame_socket_focus_dir(lang: Language, arch_idx: usize) -> &'static str {
    match (arch_idx.min(3), lang) {
        (0, Language::ZhCn) => "优先升级 3×3 攻速/暴击/物理吸血孔",
        (0, Language::ZhTw) => "優先升級 3×3 攻速/暴擊/物理吸血孔",
        (0, _) => "Focus 3×3 Upgrader: Crit / AS / Phys Lifesteal",
        (1, Language::ZhCn) => "优先升级 3×3 冷却/法强/技能吸血孔",
        (1, Language::ZhTw) => "優先升級 3×3 冷卻/法強/技能吸血孔",
        (1, _) => "Focus 3×3 Upgrader: CDR / Spell Amp / Spell LS",
        (2, Language::ZhCn) => "优先升级 3×3 护甲/生命/减伤孔位",
        (2, Language::ZhTw) => "優先升級 3×3 護甲/生命/減傷孔位",
        (2, _) => "Focus 3×3 Upgrader: Armor / HP / Mitigation",
        (_, Language::ZhCn) => "优先升级 3×3 团队光环/冷却/救生孔",
        (_, Language::ZhTw) => "優先升級 3×3 團隊光環/冷卻/救生孔",
        (_, _) => "Focus 3×3 Upgrader: Aura / CDR / Save Sockets",
    }
}

pub fn endgame_carrier_role_tag(lang: Language, is_main: bool) -> &'static str {
    match (lang, is_main) {
        (Language::ZhCn | Language::ZhTw, true) => "主孔",
        (_, true) => "Main",
        (Language::ZhCn | Language::ZhTw, false) => "副孔",
        (_, false) => "Sub",
    }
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
            // Traditional Chinese uses `占卜` (divination), whereas `佔` is used for occupy (`佔比`).
            let normalized = s.replace("占卜", "");
            for &ch in SIMPLIFIED_ONLY {
                assert!(
                    !normalized.contains(ch),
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

        // 6. All 830 affixes across all 10 languages (zero empty, zero raw IDs, zero CJK leaks)
        assert_eq!(db.raw.affixes.len(), 830);
        assert_eq!(catalog().affixes.len(), 830, "assets/i18n_dota2.json must contain all 830 affixes");
        for af in &db.raw.affixes {
            assert_no_simplified(&af.id, &affix_name(Language::ZhTw, &af.id, &af.zh, &af.en));
            for &lang in &Language::ALL {
                let nm = affix_name(lang, &af.id, &af.zh, &af.en);
                assert!(!nm.trim().is_empty(), "Empty affix {} for {lang:?}", af.id);
                assert!(!nm.starts_with("item_"), "Raw affix ID for {lang:?}: {nm}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&nm), "CJK leak in affix {} ({lang:?}): {nm}", af.id);
                }
            }
        }

        // 7. V2b strongly-typed overlay tag formatters + 4-color legend labels across all 10 languages
        use crate::core::midway::augment::{PlacementReason, UnusableReason};
        use crate::core::midway::mom_engine::{RewardBannerTag, RewardReasonTag};
        use crate::core::midway::pregame::SocketHintTag;
        use crate::core::midway::shop::{OverlayTag, RerollTag};

        let sample_overlay_tags = [
            OverlayTag::Finish(1),
            OverlayTag::Buy(2),
            OverlayTag::Pin,
            OverlayTag::Unpin,
        ];
        let sample_reroll_tags = [
            RerollTag::FreeReroll { free_left: 1 },
            RerollTag::FreeReroll { free_left: 2 },
            RerollTag::PaidReroll { cost: 200, is_final_shop: false },
            RerollTag::PaidReroll { cost: 100, is_final_shop: true },
        ];
        let sample_socket_tags = [
            SocketHintTag::Socket { reason: PlacementReason::PassiveCharge },
            SocketHintTag::ReplaceSocket,
            SocketHintTag::InheritTo { final_item_id: "item_dc_ballista".to_string() },
            SocketHintTag::InheritAny,
            SocketHintTag::SocketAny,
            SocketHintTag::UpgradeSocket { from_tier: 2 },
            SocketHintTag::CleanseSocket,
            SocketHintTag::NoUpgradeTarget,
            SocketHintTag::NoCleanseTarget,
            SocketHintTag::HoldFor { item_id: "item_dc_ballista".to_string() },
            SocketHintTag::FullHold,
            SocketHintTag::Unusable(UnusableReason::EldritchCurse),
            SocketHintTag::Unusable(UnusableReason::RequiresShard),
            SocketHintTag::Unusable(UnusableReason::RequiresScepter),
            SocketHintTag::Unusable(UnusableReason::MissingSouvenir),
            SocketHintTag::Unusable(UnusableReason::OtherHeroOnly),
            SocketHintTag::Unusable(UnusableReason::NoEmptySocket),
            SocketHintTag::Unusable(UnusableReason::NoCompatibleTarget),
        ];
        let sample_reward_reasons = [
            RewardReasonTag::PassiveChargeFor { item_id: "item_mjollnir".to_string() },
            RewardReasonTag::SynergyTarget { item_id: "item_greater_crit".to_string() },
            RewardReasonTag::InsufficientGold,
            RewardReasonTag::MissingSouvenir,
            RewardReasonTag::SampleCount(42),
        ];

        for &lang in &Language::ALL {
            for t in &sample_overlay_tags {
                let s = format_overlay_tag(lang, t);
                assert!(!s.is_empty(), "empty overlay tag {t:?} in {lang:?}");
                assert!(!s.contains("item_"), "raw item id in {t:?} ({lang:?}): {s}");
                if lang == Language::ZhTw {
                    assert_no_simplified(&format!("{t:?}"), &s);
                }
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&s), "CJK leak in {t:?} ({lang:?}): {s}");
                }
            }
            for t in &sample_reroll_tags {
                let s = format_reroll_tag(lang, *t);
                assert!(!s.is_empty());
                if lang == Language::ZhTw {
                    assert_no_simplified(&format!("{t:?}"), &s);
                }
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&s), "CJK leak in {t:?} ({lang:?}): {s}");
                }
            }
            for t in &sample_socket_tags {
                let s = format_socket_hint(lang, t);
                assert!(!s.is_empty());
                assert!(!s.contains("item_"));
                if lang == Language::ZhTw {
                    assert_no_simplified(&format!("{t:?}"), &s);
                }
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&s), "CJK leak in {t:?} ({lang:?}): {s}");
                }
            }
            let banner = format_reward_banner(lang, RewardBannerTag::Skip);
            assert!(!banner.is_empty());
            if lang == Language::ZhTw {
                assert_no_simplified("reward_banner", &banner);
            }
            if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                assert!(!contains_cjk(&banner), "CJK leak in reward_banner ({lang:?}): {banner}");
            }
            let pick_p = format_reward_pick_prefix(lang);
            assert!(!pick_p.is_empty());
            if lang == Language::ZhTw {
                assert_no_simplified("reward_pick_prefix", pick_p);
            }
            if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                assert!(!contains_cjk(pick_p), "CJK leak in reward_pick_prefix ({lang:?}): {pick_p}");
            }
            for r in &sample_reward_reasons {
                let s = format_reward_reason(lang, r);
                assert!(!s.is_empty());
                assert!(!s.contains("item_"));
                if lang == Language::ZhTw {
                    assert_no_simplified(&format!("{r:?}"), &s);
                }
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&s), "CJK leak in {r:?} ({lang:?}): {s}");
                }
            }
            let cust = format_visitor_custody(lang, "item_dc_ballista");
            assert!(!cust.contains("item_"));
            if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                assert!(!contains_cjk(&cust), "CJK leak in visitor custody ({lang:?}): {cust}");
            }
        }
    }

    #[test]
    fn test_no_bare_cjk_literals() {
        use std::path::{Path, PathBuf};

        fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    collect_rs(&p, out);
                } else if p.extension().is_some_and(|e| e == "rs") {
                    out.push(p);
                }
            }
        }

        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        collect_rs(&manifest_dir.join("src/core"), &mut files);
        collect_rs(&manifest_dir.join("src/platform"), &mut files);
        files.sort();

        // Legitimate dictionary & in-game Chinese OCR token tables (zero legacy exemptions):
        const EXEMPT_EXACT: &[&str] = &[
            "src/core/i18n.rs",
            "src/core/midway/mom/advise.rs",
            "src/core/midway/mom/augs.rs",
            "src/core/midway/mom/data.rs",
            "src/core/midway/mom/engine.rs",
            "src/core/midway/mom/read.rs",
            "src/core/midway/mom/text.rs",
            "src/core/midway/mom/tongue.rs",
            "src/core/midway/mom_engine.rs",
            "src/core/midway/mom_icons.rs",
            "src/core/midway/pregame.rs",
            "src/core/midway/vision.rs",
            "src/core/midway/visitor_item_picker.rs",
            "src/core/midway/mod.rs",
        ];

        let mut violations = Vec::new();
        for path in &files {
            let rel = path
                .strip_prefix(manifest_dir)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            if EXEMPT_EXACT.contains(&rel.as_str()) {
                continue;
            }
            let src = std::fs::read_to_string(path).expect("read source file");
            let mut in_test_mod = false;
            let mut in_block_comment = false;
            for (idx, line) in src.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("#[cfg(test)]") {
                    in_test_mod = true;
                }
                if in_test_mod {
                    continue;
                }
                // Strip `//` and `/* ... */` comments conservatively
                let mut code = String::with_capacity(line.len());
                let bytes = line.as_bytes();
                let mut i = 0;
                while i < bytes.len() {
                    if in_block_comment {
                        if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                            in_block_comment = false;
                            i += 2;
                        } else {
                            i += 1;
                        }
                    } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                        break;
                    } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        in_block_comment = true;
                        i += 2;
                    } else {
                        let ch = line[i..].chars().next().unwrap();
                        code.push(ch);
                        i += ch.len_utf8();
                    }
                }
                if contains_cjk(&code) {
                    violations.push(format!("{rel}:{}: {}", idx + 1, code.trim()));
                }
            }
        }
        assert!(
            violations.is_empty(),
            "Bare CJK literals found outside i18n.rs / OCR tables:\n{}",
            violations.join("\n")
        );
    }

    #[test]
    fn test_skill_target_display_name_and_draft_i18n_all_10_langs() {
        let db = crate::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../assets/midway_data.json"
        ))
        .unwrap();
        let mut checked_targets = 0usize;
        for h in &db.raw.heroes {
            let mut arch_ids: Vec<&str> = h.build_archetypes.iter().map(|a| a.id.as_str()).collect();
            if let Some(agh) = &h.aghanim_archetype {
                arch_ids.push(agh.id.as_str());
            }
            for arch_id in arch_ids {
                let profile = db.classify_arch_skills(&h.npc, arch_id);
                let all_skills: Vec<&str> = profile
                    .core_skills
                    .iter()
                    .map(|(s, _)| s.as_str())
                    .chain(profile.support_skills.iter().map(|s| s.as_str()))
                    .chain(profile.off_build_skills.iter().map(|s| s.as_str()))
                    .collect();
                for sk in all_skills {
                    assert!(
                        !sk.trim().is_empty(),
                        "Empty skill target leaked into ArchSkillProfile for {} / {}",
                        h.npc,
                        arch_id
                    );
                    checked_targets += 1;
                    for &lang in &Language::ALL {
                        let disp = skill_target_display_name(lang, &db, sk);
                        assert!(
                            !disp.trim().is_empty(),
                            "Empty display name for skill {sk} in {lang:?}"
                        );
                        assert!(
                            !disp.contains('_') && !disp.contains("_dc"),
                            "Raw snake_case skill ID leaked for {sk} in {lang:?}: {disp}"
                        );
                        if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                            assert!(
                                !contains_cjk(&disp),
                                "CJK leaked into skill {sk} in {lang:?}: {disp}"
                            );
                        }
                    }
                }
            }
        }
        assert!(checked_targets > 0, "Expected non-empty hero skill profiles");
        // Empty input returns empty string cleanly
        assert_eq!(skill_target_display_name(Language::ZhCn, &db, "   "), "");

        // Verify Draft engine role_gaps & balance.summary across all 10 languages (zero ZhTw simplified, zero non-EN English fallback)
        let hero_db = crate::core::model::HeroDb::load_with_embedded_baseline(
            None,
            include_bytes!("../../assets/meta_matrix.json"),
        )
        .unwrap();
        let mut draft = crate::core::model::DraftState::default();
        draft.radiant_picks[0] = Some(1);
        draft.radiant_picks[1] = Some(35);
        draft.dire_picks[0] = Some(2);
        let en_report = crate::core::engine::recommend_i18n(
            &hero_db,
            &draft,
            &std::collections::HashSet::new(),
            5,
            Language::EnUs,
        );
        for &lang in &Language::ALL {
            let rep = crate::core::engine::recommend_i18n(
                &hero_db,
                &draft,
                &std::collections::HashSet::new(),
                5,
                lang,
            );
            assert!(!rep.role_gaps.is_empty());
            assert!(!rep.balance.summary.is_empty());
            if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                assert!(
                    !contains_cjk(&rep.balance.summary),
                    "CJK leak in balance.summary ({lang:?}): {}",
                    rep.balance.summary
                );
                for g in &rep.role_gaps {
                    assert!(!contains_cjk(g), "CJK leak in role_gap ({lang:?}): {g}");
                }
            }
            if lang != Language::EnUs {
                assert_ne!(
                    rep.balance.summary, en_report.balance.summary,
                    "balance.summary fell back to English for {lang:?}"
                );
                assert_ne!(
                    rep.role_gaps, en_report.role_gaps,
                    "role_gaps fell back to English for {lang:?}"
                );
            }
        }
    }

    #[test]
    fn v05_all_10_languages_cover_minimalist_overlay_and_skill_prio_labels() {
        use crate::core::midway::mom_engine::SkillUpHint;
        use crate::core::midway::shop::OverlayTag;

        let skill_diff = SkillUpHint {
            key_label: "W".to_string(),
            ability_id: "kunkka_tidebringer".to_string(),
            ability_zh: "潮汐使者".to_string(),
            ready_now: true,
            next_level: 1,
            slot_index: 1,
            total_slots: 4,
            is_starred_prio: true,
            data_diff_key: Some("Q".to_string()),
        };

        for lang in Language::ALL {
            for &key in UiKey::ALL {
                assert!(
                    !tr(lang, key).trim().is_empty(),
                    "UiKey::{key:?} must be non-empty for {lang:?}"
                );
            }
            for tag in [
                OverlayTag::Buy(1),
                OverlayTag::Finish(2),
                OverlayTag::Pin,
                OverlayTag::Unpin,
            ] {
                assert!(!format_overlay_tag(lang, &tag).trim().is_empty());
            }
            assert!(!format_save_gold_note(lang, "item_dc_ballista").trim().is_empty());
            let sk_s = format_skill_up_label(lang, &skill_diff);
            let expected_star = format!("★ {}", tr(lang, UiKey::OverlaySkillUp));
            assert_eq!(
                sk_s, expected_star,
                "starred format_skill_up_label mismatch for {lang:?}: {sk_s}"
            );
            for forbidden in ["Q+", "W+", "E+", "R+", ":Q)", ":W)", ":E)", ":R)"] {
                assert!(
                    !sk_s.contains(forbidden),
                    "format_skill_up_label leaked hotkey '{forbidden}' for {lang:?}: {sk_s}"
                );
            }
            let mut skill_default = skill_diff.clone();
            skill_default.is_starred_prio = false;
            skill_default.data_diff_key = None;
            let sk_def = format_skill_up_label(lang, &skill_default);
            assert_eq!(sk_def, tr(lang, UiKey::OverlaySkillUp));
        }
    }

    #[test]
    fn v05_rename_all_10_languages_have_zero_legacy_brand_strings() {
        for &lang in &Language::ALL {
            for &key in UiKey::ALL {
                let s = tr(lang, key);
                assert!(
                    !s.to_ascii_lowercase().contains("fulcrum"),
                    "legacy brand string leaked in UiKey::{key:?} for {lang:?}: {s:?}"
                );
            }
            assert!(
                tr(lang, UiKey::AboutApp).contains("DBT"),
                "UiKey::AboutApp must reference DBT for {lang:?}"
            );
        }
    }

    #[test]
    fn v061_section_headers_have_zero_redundant_recommended_across_10_langs() {
        let header_keys = [
            UiKey::KitsSectionTitle,
            UiKey::MidwaySecAugments,
            UiKey::MidwaySecSkillRoute,
            UiKey::MidwaySecSouvenirs,
            UiKey::HeroRecsTitle,
            UiKey::MidwayBackToPicks,
            UiKey::PickRecs,
            UiKey::BanRecs,
        ];
        let banned = [
            "推荐",
            "推薦",
            "recommended",
            "おすすめ",
            "추천",
            "empfohlen",
            "recommandé",
            "conseillé",
            "recomendad",
        ];
        for &lang in &Language::ALL {
            for &key in &header_keys {
                let s = tr(lang, key);
                let low = s.to_lowercase();
                for kw in &banned {
                    assert!(
                        !low.contains(kw),
                        "Redundant recommendation word {kw:?} found in UiKey::{key:?} ({lang:?}): {s:?}"
                    );
                }
            }
        }
        assert_eq!(tr(Language::ZhCn, UiKey::KitsSectionTitle), "出装方案");
        assert_eq!(tr(Language::ZhCn, UiKey::MidwaySecAugments), "强化");
        assert_eq!(tr(Language::ZhCn, UiKey::MidwaySecSkillRoute), "加点路线");
        assert_eq!(tr(Language::EnUs, UiKey::MidwaySecSkillRoute), "Ability Build");
        assert_eq!(tr(Language::ZhCn, UiKey::MidwaySecSouvenirs), "纪念品");
        assert_eq!(tr(Language::ZhCn, UiKey::HeroRecsTitle), "英雄选择");
        assert_eq!(tr(Language::ZhCn, UiKey::PickRecs), "优选英雄");
        assert_eq!(tr(Language::ZhCn, UiKey::BanRecs), "优先禁用");
    }

    #[test]
    fn v062_all_17_visitors_and_options_10_lang_zero_fallback_and_official_names() {
        use crate::core::midway::mom_engine::{
            AttrKind, ClownEffectKind, RewardReasonTag,
        };

        // 1. Official Simplified Chinese names for all 17 visitors (zero transliterated private names)
        let official_zh_pairs = [
            ("Ditto", "复印哥"),
            ("Shifty", "老滑头"),
            ("AugmentSmith", "老滑头"),
            ("Smitty", "老铁"),
            ("AugmentTuner", "老铁"),
            ("Recycleseus", "破烂王"),
            ("Scrappy", "破烂王"),
            ("Doozy", "超绝蛙"),
            ("Pogo", "波戈"),
            ("ScrollDealer", "波戈"),
            ("Asmodeal", "阿斯摩蒂尔"),
            ("LifeBroker", "阿斯摩蒂尔"),
            ("Eggmund", "蛋叔"),
            ("EggKeeper", "蛋叔"),
            ("Rubick", "拉比克"),
            ("Fortuna", "福尔图娜"),
            ("OgreMagi", "福尔图娜"),
            ("Crumpy", "炸毛怪"),
            ("SouvenirDealer", "炸毛怪"),
            ("DoorPrize", "开局纪念品"),
            ("Bashy", "斯小达"),
            ("Keeno", "憨包"),
            ("Tonko", "憨包"),
            ("Tubby", "肥仔"),
            ("Splashy", "斯小拉"),
            ("Zappy", "闪闪"),
        ];
        for (npc, expected_zh) in official_zh_pairs {
            assert_eq!(
                visitor_name(Language::ZhCn, npc),
                expected_zh,
                "visitor_name(ZhCn, {npc}) must match official translation"
            );
            assert_eq!(
                crate::core::midway::mom_engine::npc_zh_label(npc),
                expected_zh,
                "mom_engine::npc_zh_label({npc}) must share single source of truth"
            );
            for &lang in &Language::ALL {
                let s = visitor_name(lang, npc);
                assert!(!s.is_empty());
                assert_ne!(
                    s,
                    visitor_name(lang, "__unknown_npc__"),
                    "visitor_name({lang:?}, {npc}) fell back to generic Visitor!"
                );
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(
                        !contains_cjk(s),
                        "CJK leak in visitor_name({lang:?}, {npc}): {s}"
                    );
                }
            }
        }

        // 2. Exhaustive 10-language zero-fallback check for ALL visitor option IDs
        let all_opts: &[&str] = &[
            "duplicate",
            "scrap",
            "reroll",
            "fill",
            "collect",
            "nothing_to_collect",
            "leave",
            "decline_egg",
            "charge",
            "item_extra_charge",
            "amplifier",
            "universal_amplifier",
            "hexed",
            "trade_shop_discount",
            "trade_gold",
            "trade_unwavering_condition",
            "take_egg",
            "turn_in_egg",
            "double_or_nothing",
            "augment",
            "souvenir_augment",
            "random_souvenir",
            "give_item",
            "buy_item_dark_carnival_tome_of_aghanim",
            "buy_item_dark_carnival_scroll_of_aghanim",
            "buy",
            "buy_second",
            "buy_cleanse_tool",
            "random_affix",
            "random_gold",
            "gain",
            "gold",
            "grow",
            "shrink",
            "cooldown_reduction",
            "aoe_bonus",
            "glass_cannon",
            "spell_amp",
            "magic_resistance",
            // Full EventNPC affix IDs
            "item_dark_carnival_affix_event_npc_tiny_grow",
            "item_dark_carnival_affix_event_npc_tiny_shrink",
            "item_dark_carnival_affix_event_npc_tonko_cooldown_reduction",
            "item_dark_carnival_affix_event_npc_tonko_aoe_bonus",
            "item_dark_carnival_affix_event_npc_glass_cannon",
            "item_dark_carnival_affix_event_npc_zappy_spell_amp",
            "item_dark_carnival_affix_event_npc_zappy_magic_resistance",
            "item_dark_carnival_affix_event_npc_life_broker_shop_discount",
            // All 12 Splashy swaps (both short and full affix IDs)
            "plunge_str_agi",
            "plunge_str_int",
            "plunge_agi_str",
            "plunge_agi_int",
            "plunge_int_str",
            "plunge_int_agi",
            "splash_str_agi",
            "splash_str_int",
            "splash_agi_str",
            "splash_agi_int",
            "splash_int_str",
            "splash_int_agi",
            "item_dark_carnival_affix_event_npc_splashy_plunge_str_agi",
            "item_dark_carnival_affix_event_npc_splashy_splash_int_agi",
        ];

        for &lang in &Language::ALL {
            let fallback_sentinel = visitor_option_name(lang, "__nonexistent_visitor_opt__");
            for &opt in all_opts {
                let lbl = visitor_option_name(lang, opt);
                assert!(!lbl.is_empty(), "empty option {opt} in {lang:?}");
                assert_ne!(
                    lbl, fallback_sentinel,
                    "visitor_option_name({lang:?}, {opt:?}) fell back to generic {fallback_sentinel:?}!"
                );
                assert_ne!(lbl, opt, "raw option id leaked in {lang:?}: {opt}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(
                        !contains_cjk(&lbl),
                        "CJK leak in visitor_option_name({lang:?}, {opt}): {lbl}"
                    );
                }
            }

            // Pogo free 3-pick must NEVER contain "购买" / "購買" / "Buy" / "Купить" / "購入" / "구매"
            for pogo_opt in ["buy", "buy_cleanse_tool"] {
                let lbl = visitor_option_name(lang, pogo_opt);
                let low = lbl.to_lowercase();
                for bad in ["购买", "購買", "buy", "купить", "購入", "구매", "kaufen", "acheter", "comprar"] {
                    assert!(
                        !low.contains(bad),
                        "Pogo free tool {pogo_opt} ({lang:?}) still contains buy word {bad:?}: {lbl:?}"
                    );
                }
            }

            // Asmodeal trade_gold must NEVER be "金色"
            let tg = visitor_option_name(lang, "trade_gold");
            assert_ne!(tg, "金色", "Asmodeal trade_gold regressed to 金色!");

            // All 12 Splashy swaps must be mutually distinct in every language (never collapsed to "Attribute Swap")
            let mut splashy_labels = std::collections::HashSet::new();
            for sopt in [
                "plunge_str_agi", "plunge_str_int", "plunge_agi_str",
                "plunge_agi_int", "plunge_int_str", "plunge_int_agi",
                "splash_str_agi", "splash_str_int", "splash_agi_str",
                "splash_agi_int", "splash_int_str", "splash_int_agi",
            ] {
                let lbl = visitor_option_name(lang, sopt);
                assert!(
                    splashy_labels.insert(lbl.clone()),
                    "Splashy swap {sopt} collapsed to duplicate label {lbl:?} in {lang:?}"
                );
            }
        }
        assert_eq!(visitor_option_name(Language::ZhCn, "trade_gold"), "换取金币");
        assert_eq!(visitor_option_name(Language::ZhCn, "buy"), "强化升级工具");
        assert_eq!(visitor_option_name(Language::ZhCn, "buy_cleanse_tool"), "强化净化工具");
        assert_eq!(visitor_option_name(Language::ZhCn, "random_affix"), "随机强化");

        // 3. Exhaustive 10-language check for ALL RewardReasonTag variants (incl. strict zh-TW check)
        let all_reasons = [
            RewardReasonTag::PassiveChargeFor { item_id: "item_dc_ballista".into() },
            RewardReasonTag::SynergyTarget { item_id: "item_echo_sabre".into() },
            RewardReasonTag::InsufficientGold,
            RewardReasonTag::MissingSouvenir,
            RewardReasonTag::LastLifeGuard,
            RewardReasonTag::TooLateForDiscount,
            RewardReasonTag::TooLateForCustody,
            RewardReasonTag::AlreadyOwnedPermanent,
            RewardReasonTag::EmptyBag,
            RewardReasonTag::AllCoreItems,
            RewardReasonTag::NoOpenSockets,
            RewardReasonTag::SampleCount(128),
            RewardReasonTag::CostsOneMaxLife,
            RewardReasonTag::DiscountCostsLife,
            RewardReasonTag::CustodyGoodAugments,
            RewardReasonTag::InstantDuplicateAugment,
            RewardReasonTag::CustodyEmptySockets,
            RewardReasonTag::LowLivesCustodyRisk,
            RewardReasonTag::RerollWeakAugments,
            RewardReasonTag::ScrapNonCoreOnly,
            RewardReasonTag::GiveIdleItem,
            RewardReasonTag::CollectCustodyItem,
            RewardReasonTag::UpgradeAugmentRarity,
            RewardReasonTag::CleanseCurse,
            RewardReasonTag::CleanseWeakness,
            RewardReasonTag::RandomAugmentOption,
            RewardReasonTag::RandomSouvenirOption,
            RewardReasonTag::FortunaHighEv,
            RewardReasonTag::EggTeamGold,
            RewardReasonTag::EggCashOut,
            RewardReasonTag::EggDoubleRisk,
            RewardReasonTag::GoldForBuild,
            RewardReasonTag::ClownTradeoff(ClownEffectKind::TubbyGrow),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::TubbyShrink),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::KeenoCdr),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::KeenoAoe),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::BashyGlassCannon),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::ZappySpellAmp),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::ZappyMagicRes),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::SplashySwap {
                is_plunge: true,
                gain: AttrKind::Str,
                lose: AttrKind::Agi,
            }),
            RewardReasonTag::ClownTradeoff(ClownEffectKind::SplashySwap {
                is_plunge: false,
                gain: AttrKind::Int,
                lose: AttrKind::Str,
            }),
        ];
        const SIMP_CHECK: &[char] = &[
            '钱', '仅', '临', '终', '无', '备', '为', '装', '点', '价', '带', '强', '暂',
            '残', '险', '随', '门', '报', '废', '闲', '净', '诅', '获', '机', '纪', '于',
            '稳', '疗', '换', '队', '兑', '现', '归', '补', '经', '济', '缩', '范', '围',
            '输', '伤', '复', '头', '铁', '烂', '绝', '尔', '图', '达', '闪', '潜', '溅',
            '满', '镶', '调', '献', '离', '开', '宝', '购', '书', '币',
        ];
        for &lang in &Language::ALL {
            for r in &all_reasons {
                let s = format_reward_reason(lang, r);
                assert!(!s.is_empty(), "empty reason {r:?} in {lang:?}");
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(&s), "CJK leak in reason {r:?} ({lang:?}): {s}");
                }
                if lang == Language::ZhTw {
                    for &ch in SIMP_CHECK {
                        assert!(
                            !s.contains(ch),
                            "Simplified char '{ch}' leaked into zh-TW reason {r:?}: {s}"
                        );
                    }
                }
            }
            if lang == Language::ZhTw {
                for &opt in all_opts {
                    let lbl = visitor_option_name(lang, opt);
                    for &ch in SIMP_CHECK {
                        assert!(
                            !lbl.contains(ch),
                            "Simplified char '{ch}' leaked into zh-TW option {opt}: {lbl}"
                        );
                    }
                }
                for &(npc, _) in &official_zh_pairs {
                    let lbl = visitor_name(lang, npc);
                    for &ch in SIMP_CHECK {
                        assert!(
                            !lbl.contains(ch),
                            "Simplified char '{ch}' leaked into zh-TW visitor {npc}: {lbl}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn v077_all_27_dc_item_aliases_resolve_identically_in_i18n() {
        let dc_keys: Vec<String> = catalog()
            .items
            .keys()
            .filter(|k| k.starts_with("item_dc_"))
            .cloned()
            .collect();
        assert_eq!(dc_keys.len(), 27, "expected 27 item_dc_* entries in i18n catalog");
        for dc_key in &dc_keys {
            let slug = dc_key.strip_prefix("item_dc_").unwrap();
            let raw_alias = format!("item_{slug}");
            assert_eq!(
                canonical_item_key(&raw_alias),
                dc_key.as_str(),
                "canonical_item_key must map {raw_alias} -> {dc_key}"
            );
            for &lang in &Language::ALL {
                let expected = item_name(lang, dc_key, "FALLBACK_ZH", "FALLBACK_EN");
                let actual = item_name(lang, &raw_alias, "FALLBACK_ZH", "FALLBACK_EN");
                assert_ne!(expected, "FALLBACK_ZH");
                assert_ne!(expected, "FALLBACK_EN");
                assert_eq!(
                    actual, expected,
                    "{raw_alias} must resolve identically to {dc_key} in {lang:?}"
                );
            }
        }
        assert_eq!(
            canonical_item_key("item_vambrace_agi"),
            "item_dc_vambrace"
        );
        assert_eq!(canonical_item_key("item_apex_int"), "item_dc_apex");
    }
}
