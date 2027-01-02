#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod d2d;
#[cfg(windows)]
pub mod gpui_app;
pub mod gpui_assets;
pub mod gpui_bevel;
pub mod gpui_chrome;
pub mod gpui_draft;
pub mod gpui_flex_endgame;
pub mod gpui_midway;
pub mod gpui_perk_blueprint;
pub mod gpui_theme;
#[cfg(windows)]
pub mod gsi_server;
#[cfg(windows)]
pub mod midway_overlay;
#[cfg(windows)]
pub mod self_test;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod steam;
#[cfg(windows)]
pub mod updater;
#[cfg(windows)]
pub mod win32_hwnd_glue;
#[cfg(windows)]
pub mod winhttp;

use crate::core::midway::data::MidwayDb;
use crate::core::model::{HeroDb, MetaMatrix, UserPrefs};
use std::path::PathBuf;

/// Embedded baseline OpenDota high-MMR matrix (compiled into single-file .exe).
pub const EMBEDDED_META_JSON: &[u8] = include_bytes!("../../assets/meta_matrix.json");

/// Embedded offline 16:9 Valve/Steam hero portrait atlas (`FPA1` binary format, ~2-3 MB).
pub const EMBEDDED_PORTRAIT_ATLAS: &[u8] = include_bytes!("../../assets/hero_portraits.bin");

/// Embedded Mode 2 (Midway of Madness) curated item/hero/affix/souvenir database.
pub const EMBEDDED_MIDWAY_DATA: &[u8] = include_bytes!("../../assets/midway_data.json");

/// Embedded Mode 2 (Midway of Madness) 199-item icon atlas (`FPA1` binary format).
pub const EMBEDDED_MIDWAY_ITEMS: &[u8] = include_bytes!("../../assets/midway_items.bin");

/// Embedded Mode 2 (Midway of Madness) official ability, souvenir & item-affix icon atlas (`FPA1`).
pub const EMBEDDED_MIDWAY_AUG_ICONS: &[u8] = include_bytes!("../../assets/midway_aug_icons.bin");

/// Embedded official Dota 2 Build Tracker (DBT) brand icon PNG.
pub const EMBEDDED_BRAND_ICON: &[u8] = include_bytes!("../../assets/icon.png");

#[cfg(windows)]
pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Detect the host OS UI language in the platform layer and map it into `core::i18n::Language`.
pub fn detect_system_language() -> crate::core::i18n::Language {
    #[cfg(windows)]
    {
        let langid = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        crate::core::i18n::language_from_win32_langid(langid)
    }
    #[cfg(not(windows))]
    {
        crate::core::i18n::detect_posix_language()
    }
}

/// Open an HTTPS URL in the user's default browser via `ShellExecuteW`.
#[cfg(windows)]
pub fn open_url_in_browser(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op = to_wide_null("open");
    let target = to_wide_null(url);
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Copy UTF-8 text to the Windows clipboard as `CF_UNICODETEXT`.
#[cfg(windows)]
pub fn copy_text_to_clipboard(hwnd: windows::Win32::Foundation::HWND, text: &str) -> bool {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_UNICODETEXT: u32 = 13;

    let wide = to_wide_null(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);

        let ok = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok();
        if !ok {
            let _ = GlobalFree(hmem);
        }
        let _ = CloseClipboard();
        ok
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    crate::core::model::resolve_and_migrate_data_dir(&base)
}

pub fn prefs_path() -> PathBuf {
    data_dir().join("prefs.json")
}

pub fn local_matrix_path() -> PathBuf {
    data_dir().join("meta_matrix.json")
}

pub fn load_prefs() -> UserPrefs {
    let p = prefs_path();
    std::fs::read(&p)
        .ok()
        .and_then(|b| UserPrefs::from_json_bytes(&b).ok())
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &UserPrefs) {
    let p = prefs_path();
    if let Ok(json) = serde_json::to_vec_pretty(prefs) {
        let _ = std::fs::write(p, json);
    }
}

pub fn load_hero_db() -> HeroDb {
    let local_bytes = std::fs::read(local_matrix_path()).ok();
    HeroDb::load_with_embedded_baseline(local_bytes.as_deref(), EMBEDDED_META_JSON)
        .expect("embedded meta_matrix.json must be valid")
}

pub fn load_midway_db() -> MidwayDb {
    MidwayDb::from_json(EMBEDDED_MIDWAY_DATA).expect("embedded midway_data.json must be valid")
}

pub fn save_local_matrix(matrix: &MetaMatrix) -> Result<(), String> {
    let mut merged = matrix.clone();
    if let Ok(embedded) = serde_json::from_slice::<MetaMatrix>(EMBEDDED_META_JSON) {
        merged.merge_missing_heroes_from(&embedded);
    }
    let bytes = serde_json::to_vec(&merged).map_err(|e| e.to_string())?;
    std::fs::write(local_matrix_path(), bytes).map_err(|e| e.to_string())
}
