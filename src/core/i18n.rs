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
    StatusModelReady,
    // Mode 1 Draft BP UI
    DraftModeAp,
    DraftModeCm,
    DraftAutoRole,
    DraftComfortOnly,
    DraftSwitchSide,
    DraftSearchHint,
    DraftGsiOptPrefix,
    DraftCopyBtn,
    DraftCopiedBtn,
    DraftRefreshBtn,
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
    MidwayCoreAugmentsTitle,
    MidwayCoreSkillTag,
    MidwaySupportSkillTag,
    MidwayBaseItemHint,
    MidwayOwnedTag,
    MidwayAntiqueReadyTag,
    MidwayGoldNeedPrefix,
    MidwayNoKitsHint,
    MidwayRecipeTip,
    MidwayRecipeScroll,
    MidwayTeammateHasAura,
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
    MidwaySelectHeroLabel,
    MidwayMicroAugLabel,
    MidwayMicroSkillLabel,
    MidwayMicroSouvLabel,
    MidwaySkillPromoteHint,
    MidwaySouvStarTip,
    MidwayResetBucket,
    OverlayStarredAug,
    OverlayStarredSouvPick,
    OverlayDataBest,
    OverlayDataDiffPrefix,
    OverlayDataRecPrefix,
    // About modal details
    AboutAuthorLabel,
    AboutReleaseNotes,
    AboutCredits,
    AboutNoNotes,
    // Floating click-through tooltip
    ClickThroughExitTip,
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
        UiKey::StatusModelReady,
        UiKey::DraftModeAp,
        UiKey::DraftModeCm,
        UiKey::DraftAutoRole,
        UiKey::DraftComfortOnly,
        UiKey::DraftSwitchSide,
        UiKey::DraftSearchHint,
        UiKey::DraftGsiOptPrefix,
        UiKey::DraftCopyBtn,
        UiKey::DraftCopiedBtn,
        UiKey::DraftRefreshBtn,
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
        UiKey::MidwayCoreAugmentsTitle,
        UiKey::MidwayCoreSkillTag,
        UiKey::MidwaySupportSkillTag,
        UiKey::MidwayBaseItemHint,
        UiKey::MidwayOwnedTag,
        UiKey::MidwayAntiqueReadyTag,
        UiKey::MidwayGoldNeedPrefix,
        UiKey::MidwayNoKitsHint,
        UiKey::MidwayRecipeTip,
        UiKey::MidwayRecipeScroll,
        UiKey::MidwayTeammateHasAura,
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
        UiKey::MidwaySelectHeroLabel,
        UiKey::MidwayMicroAugLabel,
        UiKey::MidwayMicroSkillLabel,
        UiKey::MidwayMicroSouvLabel,
        UiKey::MidwaySkillPromoteHint,
        UiKey::MidwaySouvStarTip,
        UiKey::MidwayResetBucket,
        UiKey::OverlayStarredAug,
        UiKey::OverlayStarredSouvPick,
        UiKey::OverlayDataBest,
        UiKey::OverlayDataDiffPrefix,
        UiKey::OverlayDataRecPrefix,
        UiKey::AboutAuthorLabel,
        UiKey::AboutReleaseNotes,
        UiKey::AboutCredits,
        UiKey::AboutNoNotes,
        UiKey::ClickThroughExitTip,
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
        UiKey::AboutApp => [
            "关于 DBT", "關於 DBT", "About DBT", "О DBT",
            "DBT について", "DBT 정보", "Über DBT", "À propos de DBT",
            "Acerca de DBT", "Sobre o DBT",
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
            "请先在面板勾选一套装备或单件目标",
            "請先在面板勾選一套裝備或單件目標",
            "Select a kit or star target items in the side panel",
            "Выберите сборку или отметьте цели в панели",
            "サイドパネルでセットまたは目標装備を選択",
            "사이드 패널에서 세트나 목표 장비를 선택",
            "Build oder Zielgegenstände im Seitenpanel wählen",
            "Sélectionnez un build ou des cibles dans le panneau",
            "Selecciona un set o marca objetivos en el panel",
            "Selecione um kit ou marque alvos no painel",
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
            "本轮无目标 · 保留金币", "本輪無目標 · 保留金幣", "No targets · Save gold",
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
        UiKey::UpdateErrNetworkTimeout => [
            "网络连接超时，请稍后重试", "網路連線逾時，請稍後重試", "Network timeout, please retry",
            "Тайм-аут сети, повторите позже", "通信がタイムアウトしました", "네트워크 시간 초과, 다시 시도하세요",
            "Zeitüberschreitung, bitte wiederholen", "Délai réseau dépassé, réessayez",
            "Tiempo de red agotado, reintenta", "Tempo de rede esgotado, tente novamente",
        ],
        UiKey::UpdateErrServiceUnavailable => [
            "更新服务暂不可用，请稍后重试", "更新服務暫不可用，請稍後重試", "Update service unavailable",
            "Сервис обновлений недоступен", "更新サービスが一時利用不可です", "업데이트 서비스를 이용할 수 없습니다",
            "Update-Dienst nicht verfügbar", "Service de mise à jour indisponible",
            "Servicio de actualización no disponible", "Serviço de atualização indisponível",
        ],
        UiKey::UpdateErrLocateDir => [
            "无法定位程序目录，请稍后重试", "無法定位程式目錄，請稍後重試", "Cannot locate app directory",
            "Не удалось найти папку программы", "アプリフォルダを特定できません", "앱 폴더를 찾을 수 없습니다",
            "App-Ordner nicht gefunden", "Dossier de l'application introuvable",
            "No se encuentra la carpeta", "Não foi possível localizar a pasta",
        ],
        UiKey::UpdateErrSwapFailed => [
            "更新替换失败，已保留当前版本", "更新替換失敗，已保留目前版本", "Update swap failed, kept current version",
            "Ошибка замены, сохранена текущая версия", "更新の置換に失敗しました", "업데이트 교체 실패, 기존 버전 유지",
            "Update fehlgeschlagen, alte Version behalten", "Échec du remplacement, version conservée",
            "Fallo al reemplazar, versión conservada", "Falha ao substituir, versão mantida",
        ],
        UiKey::UpdateErrLaunchFailed => [
            "启动新版本失败，已恢复当前版本", "啟動新版本失敗，已恢復目前版本", "Failed to launch new version, restored previous",
            "Не удалось запустить новую версию", "新バージョンの起動に失敗しました", "새 버전 실행 실패, 이전 버전 복구",
            "Start fehlgeschlagen, alte Version wiederhergestellt", "Échec du lancement, version restaurée",
            "Error al iniciar, versión restaurada", "Falha ao iniciar, versão restaurada",
        ],
        UiKey::StatusRefreshing => [
            "刷新中...", "重新整理中...", "Refreshing...", "Обновление...", "更新中...", "새로고침 중...",
            "Aktualisiere...", "Actualisation...", "Actualizando...", "Atualizando...",
        ],
        UiKey::StatusUpdated => [
            "已更新", "已更新", "Updated", "Обновлено", "更新済", "업데이트됨", "Aktualisiert", "À jour", "Actualizado", "Atualizado",
        ],
        UiKey::StatusOfflinePack => [
            "离线包", "離線包", "Offline", "Офлайн", "オフライン", "오프라인", "Offline", "Hors ligne", "Sin conexión", "Offline",
        ],
        UiKey::StatusWaitingGsi => [
            "等待 GSI", "等待 GSI", "Wait GSI", "Ожид. GSI", "GSI待機", "GSI 대기", "Warte GSI", "Att. GSI", "Esp. GSI", "Ag. GSI",
        ],
        UiKey::StatusGsiLive => [
            "GSI 已连", "GSI 已連", "GSI Live", "GSI актив.", "GSI接続", "GSI 연결", "GSI aktiv", "GSI actif", "GSI activo", "GSI ativo",
        ],
        UiKey::StatusVisionLive => [
            "视觉同步", "視覺同步", "Vision", "Зрение", "画面認識", "화면 인식", "Vision", "Vision", "Visión", "Visão",
        ],
        UiKey::StatusSpectator => [
            "观战同步", "觀戰同步", "Spectator", "Наблюдатель", "観戦同期", "관전 동기화", "Zuschauer", "Spectateur", "Espectador", "Espectador",
        ],
        UiKey::StatusUpdateFound => [
            "发现新版本", "發現新版本", "Update available", "Доступно обновление", "新バージョンあり", "새 버전 있음",
            "Update verfügbar", "Mise à jour dispo", "Actualización lista", "Atualização pronta",
        ],
        UiKey::StatusModelMissing => [
            "待下载模型", "待下載模型", "Models missing", "Нет моделей", "モデル未取得", "모델 없음",
            "Modelle fehlen", "Modèles manquants", "Faltan modelos", "Modelos ausentes",
        ],
        UiKey::StatusModelReady => [
            "模型就绪", "模型就緒", "OCR Ready", "OCR готов", "OCR準備済", "OCR 준비",
            "OCR bereit", "OCR prêt", "OCR listo", "OCR pronto",
        ],
        UiKey::DraftModeAp => [
            "全阵营", "全陣營", "All Pick", "All Pick", "オールピック", "올 픽", "All Pick", "All Pick", "All Pick", "All Pick",
        ],
        UiKey::DraftModeCm => [
            "队长模式", "隊長模式", "Captain's", "Captains", "キャプテン", "캡틴 모드", "Captains", "Capitaines", "Capitanes", "Capitães",
        ],
        UiKey::DraftAutoRole => [
            "自动", "自動", "Auto", "Авто", "自動", "자동", "Auto", "Auto", "Auto", "Auto",
        ],
        UiKey::DraftComfortOnly => [
            "常用", "常用", "Comfort", "Избр.", "得意", "선호", "Favoriten", "Favoris", "Favoritos", "Favoritos",
        ],
        UiKey::DraftSwitchSide => [
            "切视角", "切視角", "Swap Side", "Сменить", "視点切替", "진영 전환", "Seite", "Côté", "Lado", "Lado",
        ],
        UiKey::DraftSearchHint => [
            "输入英雄名或拼音简称...", "輸入英雄名或拼音簡稱...", "Search hero name or alias...",
            "Поиск героя по имени...", "ヒーロー名を検索...", "영웅 이름 검색...",
            "Helden suchen...", "Rechercher un héros...", "Buscar héroe...", "Buscar herói...",
        ],
        UiKey::DraftGsiOptPrefix => [
            "Dota 2 启动项", "Dota 2 啟動項", "Dota 2 launch option", "Параметр запуска",
            "起動オプション", "실행 옵션", "Startoption", "Option de lancement", "Opción de inicio", "Opção de início",
        ],
        UiKey::DraftCopyBtn => [
            "复制", "複製", "Copy", "Копир.", "コピー", "복사", "Kopieren", "Copier", "Copiar", "Copiar",
        ],
        UiKey::DraftCopiedBtn => [
            "已复制", "已複製", "Copied", "Скопир.", "コピー済", "복사됨", "Kopiert", "Copié", "Copiado", "Copiado",
        ],
        UiKey::DraftRefreshBtn => [
            "刷新数据", "重新整理資料", "Refresh", "Обновить", "データ更新", "새로고침", "Aktualis.", "Actualiser", "Actualizar", "Atualizar",
        ],
        UiKey::DraftBansLabel => [
            "禁用", "禁用", "Bans", "Баны", "バン", "밴", "Bans", "Bans", "Bans", "Bans",
        ],
        UiKey::DraftNoMatches => [
            "无匹配英雄", "無符合英雄", "No matching heroes", "Герои не найдены", "該当ヒーローなし", "일치하는 영웅 없음",
            "Keine Treffer", "Aucun résultat", "Sin resultados", "Sem resultados",
        ],
        UiKey::DraftStepPrefix => [
            "步", "步", "Step", "Шаг", "手", "단계", "Zug", "Tour", "Paso", "Passo",
        ],
        UiKey::DraftPickAction => [
            "选人", "選角", "Pick", "Пик", "ピック", "픽", "Pick", "Pick", "Pick", "Pick",
        ],
        UiKey::DraftBanAction => [
            "禁用", "禁用", "Ban", "Бан", "バン", "밴", "Ban", "Ban", "Ban", "Ban",
        ],
        UiKey::DraftGapInitiation => [
            "缺少先手控制", "缺少先手控制", "Needs Initiation", "Нужна инициация",
            "先手制御不足", "이니시 부족", "Braucht Initiation", "Manque d'initiation",
            "Falta iniciación", "Falta iniciação",
        ],
        UiKey::DraftGapFrontline => [
            "缺少前排承伤", "缺少前排承傷", "Needs Frontline", "Нужен танк",
            "前衛タンク不足", "전열 탱커 부족", "Braucht Frontline", "Manque de frontline",
            "Falta vanguardia", "Falta linha de frente",
        ],
        UiKey::DraftGapPhysical => [
            "缺少物理输出", "缺少物理輸出", "Needs Physical", "Нужен физ. урон",
            "物理火力不足", "물리 딜 부족", "Braucht Phys-DPS", "Manque de dégâts phys.",
            "Falta daño físico", "Falta dano físico",
        ],
        UiKey::DraftGapBurst => [
            "缺少法术爆发", "缺少法術爆發", "Needs Burst", "Нужен маг. урон",
            "魔法バースト不足", "마법 폭딜 부족", "Braucht Burst", "Manque de burst",
            "Falta daño explosivo", "Falta dano mágico",
        ],
        UiKey::DraftGapPush => [
            "缺少推进能力", "缺少推進能力", "Needs Push", "Нужен пуш",
            "プッシュ力不足", "푸시력 부족", "Braucht Push", "Manque de push",
            "Falta empuje", "Falta avanço",
        ],
        UiKey::DraftGapSupport => [
            "缺少支援辅助", "缺少支援輔助", "Needs Support", "Нужен саппорт",
            "サポート不足", "서포터 부족", "Braucht Support", "Manque de support",
            "Falta apoyo", "Falta suporte",
        ],
        UiKey::DraftGapCore => [
            "缺少核心输出", "缺少核心輸出", "Needs Core", "Нужен кор",
            "コア火力不足", "코어 딜러 부족", "Braucht Core", "Manque de core",
            "Falta núcleo", "Falta carregador",
        ],
        UiKey::DraftBalanceWaiting => [
            "等待双方阵容落位", "等待雙方陣容落位", "Waiting for picks", "Ожидание пиков",
            "ピック待機中", "픽 대기 중", "Warte auf Picks", "En attente des picks",
            "Esperando selecciones", "Aguardando escolhas",
        ],
        UiKey::DraftBalanceEven => [
            "双方阵容势均力敌 · 均势对局", "雙方陣容勢均力敵 · 均勢對局", "Even Draft",
            "Равный драфт", "互角の編成", "팽팽한 조합", "Ausgeglichener Draft",
            "Draft équilibré", "Draft parejo", "Draft equilibrado",
        ],
        UiKey::DraftBalanceRadMatchups => [
            "天辉阵容占优 · 英雄克制领先", "天輝陣容佔優 · 英雄克制領先", "Radiant Favored · Matchups",
            "Свет сильнее · Контрпики", "ラディアント有利・相性", "래디언트 유리 · 상성",
            "Radiant im Vorteil · Matchups", "Radiant favori · Matchups",
            "Radiant favorito · Matchups", "Iluminados favorito · Matchups",
        ],
        UiKey::DraftBalanceRadSynergy => [
            "天辉阵容占优 · 团战配合更佳", "天輝陣容佔優 · 團戰配合更佳", "Radiant Favored · Synergy",
            "Свет сильнее · Синергия", "ラディアント有利・連携", "래디언트 유리 · 시너지",
            "Radiant im Vorteil · Synergie", "Radiant favori · Synergie",
            "Radiant favorito · Sinergia", "Iluminados favorito · Sinergia",
        ],
        UiKey::DraftBalanceRadOverall => [
            "天辉阵容占优 · 综合强度领先", "天輝陣容佔優 · 綜合強度領先", "Radiant Favored · Overall",
            "Свет сильнее · Общий перевес", "ラディアント有利・総合力", "래디언트 유리 · 종합",
            "Radiant im Vorteil · Gesamt", "Radiant favori · Global",
            "Radiant favorito · Global", "Iluminados favorito · Geral",
        ],
        UiKey::DraftBalanceDireMatchups => [
            "夜魇阵容占优 · 后手反制领先", "夜魘陣容佔優 · 後手反制領先", "Dire Favored · Matchups",
            "Тьма сильнее · Контрпики", "ダイア有利・相性", "다이어 유리 · 상성",
            "Dire im Vorteil · Matchups", "Dire favori · Matchups",
            "Dire favorito · Matchups", "Temidos favorito · Matchups",
        ],
        UiKey::DraftBalanceDireSynergy => [
            "夜魇阵容占优 · 团战配合更佳", "夜魘陣容佔優 · 團戰配合更佳", "Dire Favored · Synergy",
            "Тьма сильнее · Синергия", "ダイア有利・連携", "다이어 유리 · 시너지",
            "Dire im Vorteil · Synergie", "Dire favori · Synergie",
            "Dire favorito · Sinergia", "Temidos favorito · Sinergia",
        ],
        UiKey::DraftBalanceDireOverall => [
            "夜魇阵容占优 · 综合强度领先", "夜魘陣容佔優 · 綜合強度領先", "Dire Favored · Overall",
            "Тьма сильнее · Общий перевес", "ダイア有利・総合力", "다이어 유리 · 종합",
            "Dire im Vorteil · Gesamt", "Dire favori · Global",
            "Dire favorito · Global", "Temidos favorito · Geral",
        ],
        UiKey::DraftReasonCounters => [
            "克制", "克制", "Counters", "Контрит", "有利", "카운터", "Kontert", "Contre", "Contrarresta", "Countera",
        ],
        UiKey::DraftReasonSynergy => [
            "配合", "配合", "Synergy", "Синергия", "相性", "시너지", "Synergie", "Synergie", "Sinergia", "Sinergia",
        ],
        UiKey::DraftReasonDenies => [
            "敌方缺少", "敵方缺少", "Denies", "Лишает", "阻止", "차단", "Verwehrt", "Prive de", "Niega", "Nega",
        ],
        UiKey::DraftReasonHighMetaWr => [
            "版本高胜率", "版本高勝率", "High Meta WR", "Топ меты", "高勝率メタ",
            "메타 고승률", "Hohe Meta-WR", "Méta fort", "Meta fuerte", "Meta forte",
        ],
        UiKey::DraftReasonThreat => [
            "高危", "高危", "Threat", "Угроза", "警戒", "위협", "Gefahr", "Menace", "Amenaza", "Ameaça",
        ],
        UiKey::DraftReasonStrongMeta => [
            "版本强势", "版本強勢", "Strong Meta", "Сильная мета", "現メタ強力",
            "강력한 메타", "Starkes Meta", "Méta fort", "Meta fuerte", "Meta forte",
        ],
        UiKey::MidwaySearchHeroHint => [
            "搜索 31 位迷乱英雄...", "搜尋 31 位迷亂英雄...", "Search 31 Midway heroes...",
            "Поиск из 31 героя...", "迷乱ヒーローを検索...", "미드웨이 영웅 검색...",
            "Midway-Helden suchen...", "Rechercher un héros...", "Buscar héroe...", "Buscar herói...",
        ],
        UiKey::MidwayBackToPicks => [
            "推荐英雄", "推薦英雄", "Hero Picks", "Выбор героя", "おすすめ英雄", "추천 영웅",
            "Heldenwahl", "Choix héros", "Héroes", "Heróis",
        ],
        UiKey::MidwayCoreAugmentsTitle => [
            "核心强化", "核心強化", "Core Augments", "Ключевые усиления", "核心強化", "핵심 강화",
            "Kern-Augments", "Améliorations clés", "Mejoras núcleo", "Aprim. núcleo",
        ],
        UiKey::MidwayCoreSkillTag => [
            "核心技能", "核心技能", "Core Skill", "Осн. скилл", "核心スキル", "핵심 스킬",
            "Kernskill", "Sort clé", "Hab. clave", "Hab. chave",
        ],
        UiKey::MidwaySupportSkillTag => [
            "辅助技能", "輔助技能", "Support", "Поддержка", "補助", "보조",
            "Support", "Soutien", "Apoyo", "Suporte",
        ],
        UiKey::MidwayBaseItemHint => [
            "基础件 · 直接购买", "基礎件 · 直接購買", "Base item · Buy directly", "Базовый предмет",
            "基本装備・直接購入", "기본 아이템 · 직접 구매", "Basisitem · Direkt kaufen",
            "Objet de base · Achat direct", "Objeto base · Compra directa", "Item base · Compra direta",
        ],
        UiKey::MidwayOwnedTag => [
            "已有", "已有", "Owned", "Есть", "所持", "보유", "Besitzt", "Acquis", "Tuyo", "Possui",
        ],
        UiKey::MidwayAntiqueReadyTag => [
            "配件齐 · 等古董", "配件齊 · 等古董", "Parts ready · Roll antique", "Части готовы",
            "素材完了・古物待ち", "재료 완료 · 유물 대기", "Teile bereit · Antik",
            "Pièces prêtes · Antique", "Piezas listas · Reliquia", "Peças prontas · Relíquia",
        ],
        UiKey::MidwayGoldNeedPrefix => [
            "差", "差", "Need ", "Нужно ", "残 ", "필요 ", "Fehlt ", "Reste ", "Falta ", "Falta ",
        ],
        UiKey::MidwayNoKitsHint => [
            "暂无该流派六件套", "暫無此流派六件套", "No 6-slot kits for this build", "Нет сборок 6 слотов",
            "このビルドの6枠構成はありません", "이 빌드의 6슬롯 세트가 없습니다",
            "Keine 6-Slot-Builds", "Aucun build 6 objets", "Sin sets de 6 objetos", "Sem kits 6 itens",
        ],
        UiKey::MidwayRecipeTip => [
            "点击单件展开合成树", "點擊單件展開合成樹", "Click item to expand recipe", "Нажмите для рецепта",
            "装備を押してレシピ展開", "아이템을 눌러 조합 트리 보기", "Klick für Rezept",
            "Cliquez pour la recette", "Pulsa para ver receta", "Clique para ver receita",
        ],
        UiKey::MidwayRecipeScroll => [
            "合成卷轴", "合成捲軸", "Recipe", "Рецепт", "レシピ", "조합법", "Rezept", "Recette", "Receta", "Receita",
        ],
        UiKey::MidwayTeammateHasAura => [
            "队友已有", "隊友已有", "Ally has", "У союзника", "味方所持", "아군 보유",
            "Verbündeter hat", "Allié possède", "Aliado tiene", "Aliado possui",
        ],
        UiKey::MidwayArchSelectHero => [
            "请先选择英雄", "請先選擇英雄", "Select a hero first", "Сначала выберите героя",
            "先にヒーローを選択", "먼저 영웅을 선택하세요", "Zuerst Helden wählen",
            "Choisissez d'abord un héros", "Elige un héroe primero", "Escolha um herói primeiro",
        ],
        UiKey::MidwayArchBestSingleWr => [
            "单英雄最高胜率", "單英雄最高勝率", "Highest hero win rate", "Лучший винрейт героя",
            "単体最高勝率", "영웅 최고 승률", "Höchste Helden-WR", "Meilleur WR du héros",
            "Mayor tasa del héroe", "Maior taxa do herói",
        ],
        UiKey::MidwayArchBestHighDiffWr => [
            "高难最高胜率", "高難最高勝率", "Highest high-diff win rate", "Лучший винрейт на высок. сложн.",
            "高難度最高勝率", "고난이도 최고 승률", "Höchste High-Diff-WR", "Meilleur WR haute diff.",
            "Mayor tasa en alta dif.", "Maior taxa em alta dif.",
        ],
        UiKey::MidwayArchTeamFrontline => [
            "前排", "前排", "Frontline", "Танк", "前衛", "전열", "Frontline", "Frontline", "Vanguardia", "Vanguarda",
        ],
        UiKey::MidwayArchTeamPhysical => [
            "物理", "物理", "Physical", "Физ", "物理", "물리", "Physisch", "Physique", "Físico", "Físico",
        ],
        UiKey::MidwayArchTeamMagic => [
            "法伤", "法傷", "Magic", "Магия", "魔法", "마법", "Magie", "Magie", "Magia", "Magia",
        ],
        UiKey::MidwayArchTeamHeal => [
            "治疗", "治療", "Healing", "Лечение", "回復", "치유", "Heilung", "Soin", "Curación", "Cura",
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
            "补前排抗伤", "補前排抗傷", "Fills frontline", "Нужен танк", "前衛補強",
            "전열 탱커 보강", "Ergänzt Frontline", "Renforce la frontline", "Cubre vanguardia", "Reforça linha de frente",
        ],
        UiKey::MidwayHeroPickGapRphys => [
            "补远程物理输出", "補遠程物理輸出", "Fills ranged physical", "Нужен дальний физ.",
            "遠距離物理補強", "원거리 물리 보강", "Ergänzt Fernkampf-DPS", "Renforce dégâts phys.",
            "Cubre daño físico", "Reforça dano físico",
        ],
        UiKey::MidwayHeroPickGapMagic => [
            "补法系清场", "補法系清場", "Fills magic clear", "Нужна маг. зачистка",
            "魔法範囲補強", "마법 광역 보강", "Ergänzt Magie-Clear", "Renforce zone magique",
            "Cubre limpieza mágica", "Reforça limpeza mágica",
        ],
        UiKey::MidwayHeroPickGapHeal => [
            "补团队治疗", "補團隊治療", "Fills team healing", "Нужно лечение",
            "チーム回復補強", "팀 치유 보강", "Ergänzt Team-Heilung", "Renforce les soins",
            "Cubre curación", "Reforça cura do time",
        ],
        UiKey::MidwayHeroPickStrongSynergy => [
            "队友配合强", "隊友配合強", "Strong ally synergy", "Сильная синергия",
            "味方連携強", "아군 시너지 강함", "Starke Synergie", "Forte synergie",
            "Fuerte sinergia", "Forte sinergia",
        ],
        UiKey::MidwayHeroPickWithAllySynergy => [
            "与队友配合强", "與隊友配合強", "Strong ally synergy", "Сильная синергия с командой",
            "味方との相性抜群", "아군과 시너지 강함", "Starke Team-Synergie", "Forte synergie d'équipe",
            "Gran sinergia con aliados", "Ótima sinergia com aliados",
        ],
        UiKey::MidwayHeroPickRoleFront => [
            "前排承伤核心", "前排承傷核心", "Frontline tank core", "Основной танк",
            "前衛タンク要員", "전열 탱킹 핵심", "Frontline-Tank-Kern", "Tank principal",
            "Núcleo de vanguardia", "Núcleo de linha de frente",
        ],
        UiKey::MidwayHeroPickRoleHeal => [
            "团队治疗续航", "團隊治療續航", "Team healing sustain", "Лечение и сустейн",
            "チーム回復維持", "팀 치유 및 유지력", "Team-Heilung & Sustain", "Soin et tenue d'équipe",
            "Curación y aguante", "Cura e sustentação",
        ],
        UiKey::MidwayHeroPickRoleMagic => [
            "法系爆发清场", "法系爆發清場", "Magic burst clear", "Магический урон и зачистка",
            "魔法バースト殲滅", "마법 폭딜 광역", "Magie-Burst-Clear", "Burst magique de zone",
            "Daño mágico en área", "Explosão mágica em área",
        ],
        UiKey::MidwayHeroPickRoleRphys => [
            "远程物理输出", "遠程物理輸出", "Ranged physical DPS", "Дальний физ. урон",
            "遠距離物理火力", "원거리 물리 딜러", "Fernkampf-Phys-DPS", "DPS physique à distance",
            "DPS físico a distancia", "DPS físico à distância",
        ],
        UiKey::MidwaySelectHeroLabel => [
            "选择英雄", "選擇英雄", "Select Hero", "Выбрать героя", "ヒーロー選択", "영웅 선택",
            "Held wählen", "Choisir héros", "Elegir héroe", "Escolher herói",
        ],
        UiKey::MidwayMicroAugLabel => [
            "强化", "強化", "Aug", "Усил.", "強化", "강화",
            "Aug", "Aug", "Mejora", "Aprim.",
        ],
        UiKey::MidwayMicroSkillLabel => [
            "加点", "加點", "Skill", "Скилл", "スキル", "스킬",
            "Skill", "Sort", "Hab.", "Hab.",
        ],
        UiKey::MidwayMicroSouvLabel => [
            "纪念品", "紀念品", "Souv", "Релик.", "記念品", "유물",
            "Relikt", "Souv.", "Reliq.", "Relíq.",
        ],
        UiKey::MidwaySkillPromoteHint => [
            "点击前移", "點擊前移", "Click to promote", "Нажми для поднятия",
            "クリックで優先度↑", "클릭하여 우선순위↑", "Klick für Prio ↑",
            "Cliquer pour monter", "Pulsa para subir", "Clique para priorizar",
        ],
        UiKey::MidwaySouvStarTip => [
            "左键流派★ 右键全局#", "左鍵流派★ 右鍵全域#", "L-click ★ · R-click #",
            "ЛКМ ★ · ПКМ #", "左クリック★ 右クリック#", "좌클릭★ 우클릭#",
            "Links ★ · Rechts #", "Clic G ★ · Clic D #", "Clic izq ★ · Der #", "Esq ★ · Dir #",
        ],
        UiKey::MidwayResetBucket => [
            "重置本项收藏", "重設本項收藏", "Reset favorites", "Сбросить избранное",
            "お気に入り初期化", "즐겨찾기 초기화", "Favoriten zurücksetzen",
            "Réinitialiser favoris", "Restablecer favoritos", "Redefinir favoritos",
        ],
        UiKey::OverlayStarredAug => [
            "★收藏", "★收藏", "★STAR", "★ИЗБР.", "★お気に入り", "★즐겨찾기",
            "★FAV", "★FAV", "★FAV", "★FAV",
        ],
        UiKey::OverlayStarredSouvPick => [
            "★收藏首选", "★收藏首選", "★STAR PICK", "★ВЫБОР ИЗБР.", "★お気に入り優先",
            "★즐겨찾기 우선", "★FAV-WAHL", "★CHOIX FAV", "★FAV ELEGIDO", "★ESCOLHA FAV",
        ],
        UiKey::OverlayDataBest => [
            "数据最优", "數據最優", "DATA BEST", "ЛУЧШИЙ ПО ДАННЫМ", "データ最適",
            "데이터 최적", "DATEN-BESTE", "MEILLEUR DATA", "MEJOR DATO", "MELHOR DADO",
        ],
        UiKey::OverlayDataDiffPrefix => [
            "数据", "數據", "Data", "Данн.", "データ", "데이터",
            "Daten", "Data", "Dato", "Dado",
        ],
        UiKey::OverlayDataRecPrefix => [
            "数据推", "數據推", "Data", "Данн.", "データ推", "데이터추천",
            "Daten", "Data", "Dato", "Dado",
        ],
        UiKey::AboutAuthorLabel => [
            "作者", "作者", "Author", "Автор", "作者", "제작자", "Autor", "Auteur", "Autor", "Autor",
        ],
        UiKey::AboutReleaseNotes => [
            "更新日志", "更新日誌", "Release Notes", "Изменения", "更新履歴", "변경 내역",
            "Änderungen", "Notes de version", "Notas de versión", "Notas da versão",
        ],
        UiKey::AboutCredits => [
            "开源非营利工具 · 数据源自 Valve Dota 2 与社区", "開源非營利工具 · 資料源自 Valve Dota 2 與社群",
            "Open-source non-profit tool · Data from Valve Dota 2 & community",
            "Открытый некоммерческий инструмент · Данные Valve Dota 2",
            "オープンソース非営利ツール・Valve Dota 2 およびコミュニティ提供",
            "오픈소스 비영리 도구 · Valve Dota 2 및 커뮤니티 데이터",
            "Open-Source-Tool · Daten von Valve Dota 2 & Community",
            "Outil open-source · Données Valve Dota 2 et communauté",
            "Herramienta open-source · Datos de Valve Dota 2 y comunidad",
            "Ferramenta open-source · Dados da Valve Dota 2 e comunidade",
        ],
        UiKey::AboutNoNotes => [
            "当前版本已稳定运行", "目前版本已穩定執行", "Running current stable release",
            "Установлена стабильная версия", "現在の安定版が稼働中です", "안정 버전 실행 중",
            "Aktuelle stabile Version aktiv", "Version stable en cours", "Versión estable activa", "Versão estável ativa",
        ],
        UiKey::ClickThroughExitTip => [
            "点击取消穿透", "點擊取消穿透", "Click to exit pass-through", "Нажмите для выхода",
            "クリックで透過解除", "클릭하여 투과 해제", "Klick zum Beenden", "Cliquer pour quitter",
            "Pulsa para salir", "Clique para sair",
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
    if let Some(af) = db.raw.affixes.iter().find(|af| af.target.trim() == target) {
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

// ==================== V2b Strongly-Typed Overlay Formatters (10-Lang Exhaustive) ====================

/// Exhaustive 10-language shop 4-state legend labels (Window 1 bottom safe-zone legend strip).
/// Order: `[Primary Buy, Core Augment, Pin / Unpin, Kit Option]`.
pub fn shop_legend_labels(lang: Language) -> [&'static str; 4] {
    match lang {
        Language::ZhCn => ["首选购买", "核心强化", "锁定管理", "备选散件"],
        Language::ZhTw => ["首選購買", "核心強化", "鎖定管理", "備選散件"],
        Language::EnUs => ["Primary Buy", "Core Augment", "Pin / Unpin", "Kit Option"],
        Language::RuRu => ["Покупка", "Ядро усил.", "Закрепление", "Запасные"],
        Language::JaJp => ["最優先購入", "核心強化", "固定管理", "予備素材"],
        Language::KoKr => ["우선 구매", "핵심 강화", "고정 관리", "예비 재료"],
        Language::DeDe => ["Hauptkauf", "Kern-Augment", "Fixieren", "Optionen"],
        Language::FrFr => ["Achat clé", "Augment cœur", "Épingler", "Options"],
        Language::EsEs => ["Compra clave", "Mejora núcleo", "Fijar", "Opciones"],
        Language::PtBr => ["Compra chave", "Aprim. núcleo", "Fixar", "Opções"],
    }
}

/// Exhaustive 10-language formatter for `OverlayTag` (zero `_` wildcard on `Language`).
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
        OverlayTag::BuyCoreAug(n) => match lang {
            Language::ZhCn => format!("购买 {n}·核心强化"),
            Language::ZhTw => format!("購買 {n}·核心強化"),
            Language::EnUs => format!("BUY {n} · CORE AUG"),
            Language::RuRu => format!("КУПИТЬ {n} · ЯДРО"),
            Language::JaJp => format!("購入 {n}·核心強化"),
            Language::KoKr => format!("구매 {n}·핵심강화"),
            Language::DeDe => format!("KAUFEN {n} · KERN"),
            Language::FrFr => format!("ACHETER {n} · CŒUR"),
            Language::EsEs => format!("COMPRAR {n} · NÚCLEO"),
            Language::PtBr => format!("COMPRAR {n} · NÚCLEO"),
        },
        OverlayTag::BuyLife => match lang {
            Language::ZhCn => "必买命",
            Language::ZhTw => "必買命",
            Language::EnUs => "BUY LIFE",
            Language::RuRu => "КУПИТЬ ЖИЗНЬ",
            Language::JaJp => "残機購入",
            Language::KoKr => "목숨 구매",
            Language::DeDe => "LEBEN KAUFEN",
            Language::FrFr => "ACHETER VIE",
            Language::EsEs => "COMPRAR VIDA",
            Language::PtBr => "COMPRAR VIDA",
        }
        .to_string(),
        OverlayTag::CoreAugTo { item_id } => {
            let item = item_name_by_id(lang, item_id);
            match lang {
                Language::ZhCn => format!("核心强化→{item}"),
                Language::ZhTw => format!("核心強化→{item}"),
                Language::EnUs => format!("CORE AUG → {item}"),
                Language::RuRu => format!("ЯДРО → {item}"),
                Language::JaJp => format!("核心強化→{item}"),
                Language::KoKr => format!("핵심강화→{item}"),
                Language::DeDe => format!("KERN → {item}"),
                Language::FrFr => format!("CŒUR → {item}"),
                Language::EsEs => format!("NÚCLEO → {item}"),
                Language::PtBr => format!("NÚCLEO → {item}"),
            }
        }
        OverlayTag::HoldAugFor { item_id } => {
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
        OverlayTag::CoreAug => match lang {
            Language::ZhCn => "核心强化",
            Language::ZhTw => "核心強化",
            Language::EnUs => "CORE AUG",
            Language::RuRu => "ЯДРО УСИЛ.",
            Language::JaJp => "核心強化",
            Language::KoKr => "핵심 강화",
            Language::DeDe => "KERN-AUG",
            Language::FrFr => "AUG CŒUR",
            Language::EsEs => "AUG NÚCLEO",
            Language::PtBr => "AUG NÚCLEO",
        }
        .to_string(),
        OverlayTag::Souvenir => match lang {
            Language::ZhCn => "纪念品",
            Language::ZhTw => "紀念品",
            Language::EnUs => "SOUVENIR",
            Language::RuRu => "СУВЕНИР",
            Language::JaJp => "記念品",
            Language::KoKr => "기념품",
            Language::DeDe => "SOUVENIR",
            Language::FrFr => "SOUVENIR",
            Language::EsEs => "RECUERDO",
            Language::PtBr => "LEMBRANÇA",
        }
        .to_string(),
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
        OverlayTag::PinLate => match lang {
            Language::ZhCn => "锁定·留后期",
            Language::ZhTw => "鎖定·留後期",
            Language::EnUs => "PIN · LATE",
            Language::RuRu => "ЗАКР. · ПОЗЖЕ",
            Language::JaJp => "固定·後半",
            Language::KoKr => "고정·후반",
            Language::DeDe => "FIX · SPÄT",
            Language::FrFr => "ÉPING. · TARD",
            Language::EsEs => "FIJAR · TARDE",
            Language::PtBr => "FIXAR · TARDE",
        }
        .to_string(),
        OverlayTag::HoldLate => match lang {
            Language::ZhCn => "留后期",
            Language::ZhTw => "留後期",
            Language::EnUs => "HOLD · LATE",
            Language::RuRu => "НА ПОЗЖЕ",
            Language::JaJp => "後半温存",
            Language::KoKr => "후반 보류",
            Language::DeDe => "FÜR SPÄTER",
            Language::FrFr => "POUR PLUS TARD",
            Language::EsEs => "MÁS TARDE",
            Language::PtBr => "P/ DEPOIS",
        }
        .to_string(),
        OverlayTag::Pinned => match lang {
            Language::ZhCn => "已锁",
            Language::ZhTw => "已鎖",
            Language::EnUs => "PINNED",
            Language::RuRu => "ЗАКРЕПЛ.",
            Language::JaJp => "固定済",
            Language::KoKr => "고정됨",
            Language::DeDe => "FIXIERT",
            Language::FrFr => "ÉPINGLÉ",
            Language::EsEs => "FIJADO",
            Language::PtBr => "FIXADO",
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
        OverlayTag::Alt => match lang {
            Language::ZhCn => "备选",
            Language::ZhTw => "備選",
            Language::EnUs => "ALT",
            Language::RuRu => "ЗАПАС",
            Language::JaJp => "予備",
            Language::KoKr => "예비",
            Language::DeDe => "ALT",
            Language::FrFr => "ALT",
            Language::EsEs => "ALT",
            Language::PtBr => "ALT",
        }
        .to_string(),
        OverlayTag::SaveSlot => match lang {
            Language::ZhCn => "留格",
            Language::ZhTw => "留格",
            Language::EnUs => "SAVE SLOT",
            Language::RuRu => "СЛОТ",
            Language::JaJp => "枠温存",
            Language::KoKr => "슬롯보존",
            Language::DeDe => "PLATZ",
            Language::FrFr => "GARDER SLOT",
            Language::EsEs => "RESERVAR",
            Language::PtBr => "GUARDAR SLOT",
        }
        .to_string(),
        OverlayTag::Overpriced => match lang {
            Language::ZhCn => "溢价·慎买",
            Language::ZhTw => "溢價·慎買",
            Language::EnUs => "OVERPRICED",
            Language::RuRu => "ДОРОГО",
            Language::JaJp => "割高·注意",
            Language::KoKr => "과가격·주의",
            Language::DeDe => "ÜBERTEUERT",
            Language::FrFr => "TROP CHER",
            Language::EsEs => "CARO",
            Language::PtBr => "CARO",
        }
        .to_string(),
        OverlayTag::BaitIntermediate {
            item_id,
            parent_id,
            miss_drop_pct,
        } => {
            let inter = item_name_by_id(lang, item_id);
            let parent = item_name_by_id(lang, parent_id);
            let pct = (*miss_drop_pct).max(0);
            match lang {
                Language::ZhCn => format!("◆底材 {inter}→{parent}(-{pct}%)"),
                Language::ZhTw => format!("◆底材 {inter}→{parent}(-{pct}%)"),
                Language::EnUs => format!("◆BAIT {inter}→{parent}(-{pct}%)"),
                Language::RuRu => format!("◆БАЗА {inter}→{parent}(-{pct}%)"),
                Language::JaJp => format!("◆下地 {inter}→{parent}(-{pct}%)"),
                Language::KoKr => format!("◆재료 {inter}→{parent}(-{pct}%)"),
                Language::DeDe => format!("◆BASIS {inter}→{parent}(-{pct}%)"),
                Language::FrFr => format!("◆BASE {inter}→{parent}(-{pct}%)"),
                Language::EsEs => format!("◆BASE {inter}→{parent}(-{pct}%)"),
                Language::PtBr => format!("◆BASE {inter}→{parent}(-{pct}%)"),
            }
        }
    }
}

/// Format counterfactual missing-item drop (`D_kit` / `D_arch`) for the 56px kit row across 10 languages.
/// Positive `miss_drop` (e.g. `0.19`) renders as `缺-19%` (CJK) / `-19%` (other).
pub fn format_miss_drop(lang: Language, miss_drop: f32) -> String {
    let pct = (miss_drop * 100.0).round() as i32;
    let abs_pct = pct.abs();
    let prefix = match lang {
        Language::ZhCn | Language::ZhTw => "缺",
        Language::JaJp => "欠",
        Language::KoKr => "결",
        Language::EnUs
        | Language::RuRu
        | Language::DeDe
        | Language::FrFr
        | Language::EsEs
        | Language::PtBr => "",
    };
    if pct > 0 {
        format!("{prefix}-{abs_pct}%")
    } else if pct < 0 {
        format!("{prefix}+{abs_pct}%")
    } else {
        format!("{prefix}0%")
    }
}

/// Format `StarredAugmentVerdict::DualBadgeDataStronger` (`★收藏(+X%)/数据推(+Y%)`) across 10 languages.
pub fn format_dual_aug_verdict(
    lang: Language,
    verdict: &crate::core::midway::augment::StarredAugmentVerdict,
) -> Option<String> {
    use crate::core::midway::augment::StarredAugmentVerdict;
    match verdict {
        StarredAugmentVerdict::DualBadgeDataStronger {
            starred_delta_pp,
            offered_delta_pp,
            ..
        } => {
            let star_lbl = tr(lang, UiKey::OverlayStarredAug);
            let data_lbl = tr(lang, UiKey::OverlayDataRecPrefix);
            let sx = if *starred_delta_pp >= 0.0 {
                format!("+{:.1}%", starred_delta_pp)
            } else {
                format!("{:.1}%", starred_delta_pp)
            };
            let sy = if *offered_delta_pp >= 0.0 {
                format!("+{:.1}%", offered_delta_pp)
            } else {
                format!("{:.1}%", offered_delta_pp)
            };
            Some(format!("{data_lbl}({sy}) > {star_lbl}({sx})"))
        }
        _ => None,
    }
}

/// Format bottom-HUD `+` skill-up label, showing amber-gold `★` + `(数据:X)` when custom `skill_prio` differs from data.
pub fn format_skill_up_label(
    lang: Language,
    hint: &crate::core::midway::mom_engine::SkillUpHint,
) -> String {
    if hint.is_starred_prio {
        if let Some(ref dk) = hint.data_diff_key {
            format!(
                "★ {}+ ({}:{})",
                hint.key_label,
                tr(lang, UiKey::OverlayDataDiffPrefix),
                dk
            )
        } else {
            format!("★ {}+", hint.key_label)
        }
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
        Language::KoKr => "추천",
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

/// Exhaustive 10-language formatter for `RewardReasonTag` (zero `_` wildcard on `Language`).
pub fn format_reward_reason(
    lang: Language,
    tag: &crate::core::midway::mom_engine::RewardReasonTag,
) -> String {
    use crate::core::midway::mom_engine::RewardReasonTag;
    match tag {
        RewardReasonTag::None => String::new(),
        RewardReasonTag::PassiveChargeFor { item_id }
        | RewardReasonTag::SynergyTarget { item_id } => {
            format!("→{}", item_name_by_id(lang, item_id))
        }
        RewardReasonTag::InsufficientGold => match lang {
            Language::ZhCn => "缺钱",
            Language::ZhTw => "缺錢",
            Language::EnUs => "Low Gold",
            Language::RuRu => "Мало золота",
            Language::JaJp => "資金不足",
            Language::KoKr => "골드 부족",
            Language::DeDe => "Wenig Gold",
            Language::FrFr => "Or insuffisant",
            Language::EsEs => "Poco oro",
            Language::PtBr => "Pouco ouro",
        }
        .to_string(),
        RewardReasonTag::MissingSouvenir => match lang {
            Language::ZhCn => "缺纪念品",
            Language::ZhTw => "缺紀念品",
            Language::EnUs => "No Souvenir",
            Language::RuRu => "Нет сувенира",
            Language::JaJp => "記念品なし",
            Language::KoKr => "기념품 없음",
            Language::DeDe => "Kein Souvenir",
            Language::FrFr => "Sans souvenir",
            Language::EsEs => "Sin recuerdo",
            Language::PtBr => "Sem lembrança",
        }
        .to_string(),
        RewardReasonTag::SampleCount(n) => match lang {
            Language::ZhCn => format!("{n}局"),
            Language::ZhTw => format!("{n}局"),
            Language::EnUs => format!("{n} games"),
            Language::RuRu => format!("{n} игр"),
            Language::JaJp => format!("{n}戦"),
            Language::KoKr => format!("{n}판"),
            Language::DeDe => format!("{n} Spiele"),
            Language::FrFr => format!("{n} parties"),
            Language::EsEs => format!("{n} part."),
            Language::PtBr => format!("{n} part."),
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
            OverlayTag::BuyCoreAug(2),
            OverlayTag::BuyLife,
            OverlayTag::CoreAugTo { item_id: "item_dc_ballista".to_string() },
            OverlayTag::HoldAugFor { item_id: "item_dc_ballista".to_string() },
            OverlayTag::CoreAug,
            OverlayTag::Souvenir,
            OverlayTag::Pin,
            OverlayTag::PinLate,
            OverlayTag::HoldLate,
            OverlayTag::Pinned,
            OverlayTag::Unpin,
            OverlayTag::Alt,
            OverlayTag::SaveSlot,
            OverlayTag::Overpriced,
        ];
        let sample_reroll_tags = [
            RerollTag::FreeReroll { free_left: 1 },
            RerollTag::FreeReroll { free_left: 2 },
            RerollTag::PaidReroll { cost: 200, is_final_shop: false },
            RerollTag::PaidReroll { cost: 100, is_final_shop: true },
        ];
        let sample_socket_tags = [
            SocketHintTag::Socket { reason: PlacementReason::PassiveCharge },
            SocketHintTag::InheritTo { final_item_id: "item_dc_ballista".to_string() },
            SocketHintTag::InheritAny,
            SocketHintTag::SocketAny,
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
            let legend = shop_legend_labels(lang);
            for lbl in legend {
                assert!(!lbl.is_empty());
                if lang == Language::ZhTw {
                    assert_no_simplified("shop_legend", lbl);
                }
                if !matches!(lang, Language::ZhCn | Language::ZhTw | Language::JaJp) {
                    assert!(!contains_cjk(lbl), "CJK leak in shop_legend ({lang:?}): {lbl}");
                }
            }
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
    fn v05_all_10_languages_cover_bait_miss_drop_dual_aug_and_skill_prio_labels() {
        use crate::core::midway::augment::StarredAugmentVerdict;
        use crate::core::midway::mom_engine::SkillUpHint;
        use crate::core::midway::shop::OverlayTag;

        let bait_tag = OverlayTag::BaitIntermediate {
            item_id: "item_dragon_lance".to_string(),
            parent_id: "item_dc_ballista".to_string(),
            miss_drop_pct: 12,
        };
        let dual = StarredAugmentVerdict::DualBadgeDataStronger {
            starred_affix_id: "a".to_string(),
            starred_delta_pp: 1.5,
            offered_affix_id: "b".to_string(),
            offered_delta_pp: 5.5,
        };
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
            let bait_s = format_overlay_tag(lang, &bait_tag);
            assert!(
                bait_s.contains("◆") && bait_s.contains("(-12%)"),
                "BaitIntermediate missing marker/pct for {lang:?}: {bait_s}"
            );
            let md_s = format_miss_drop(lang, 0.19);
            assert!(
                md_s.contains("-19%"),
                "format_miss_drop(0.19) invalid for {lang:?}: {md_s}"
            );
            let dual_s = format_dual_aug_verdict(lang, &dual).expect("dual verdict string");
            assert!(
                dual_s.contains("+1.5%")
                    && dual_s.contains("+5.5%")
                    && dual_s.contains(" > ")
                    && !dual_s.starts_with(tr(lang, UiKey::OverlayStarredAug)),
                "format_dual_aug_verdict invalid for {lang:?}: {dual_s}"
            );
            let sk_s = format_skill_up_label(lang, &skill_diff);
            assert!(
                sk_s.contains("★") && sk_s.contains("W+") && sk_s.contains(":Q)"),
                "format_skill_up_label invalid for {lang:?}: {sk_s}"
            );
        }
        assert_eq!(format_miss_drop(Language::ZhCn, 0.19), "缺-19%");
        assert!(format_overlay_tag(Language::ZhCn, &bait_tag).starts_with("◆底材 "));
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
}
