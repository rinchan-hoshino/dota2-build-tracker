pub mod app;
pub mod capture;
pub mod d2d;
pub mod gsi_server;
pub mod ocr;
pub mod overlay;
pub mod single_instance;
pub mod steam;
pub mod tray;
pub mod ui;
pub mod ui_rpg;
pub mod updater;
pub mod winhttp;

use crate::core::model::{HeroDb, MetaMatrix, UserPrefs};
use crate::core::rpg::catalog::{RpgCatalog, RpgCatalogDb};
use crate::core::rpg::copy_lint::lint_catalog;
use std::path::PathBuf;

/// Embedded baseline OpenDota high-MMR matrix (compiled into single-file .exe).
pub const EMBEDDED_META_JSON: &[u8] = include_bytes!("../../assets/meta_matrix.json");

/// Embedded offline 16:9 Valve/Steam hero portrait atlas (`FPA1` binary format, ~2-3 MB).
pub const EMBEDDED_PORTRAIT_ATLAS: &[u8] = include_bytes!("../../assets/hero_portraits.bin");

/// Embedded offline Dark Carnival Act II / Midway of Madness RPG catalog.
pub const EMBEDDED_RPG_CATALOG_JSON: &[u8] = include_bytes!("../../assets/rpg_catalog.json");

/// Embedded offline RPG item/souvenir/affix icon atlas (`FPA1` binary format).
pub const EMBEDDED_RPG_ICONS_ATLAS: &[u8] = include_bytes!("../../assets/rpg_icons.bin");

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copy UTF-8 text to the Windows clipboard as `CF_UNICODETEXT`.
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
    let dir = base.join("Fulcrum");
    let _ = std::fs::create_dir_all(&dir);

    // One-time migration from legacy %LOCALAPPDATA%\DotaBP if present
    let legacy = base.join("DotaBP");
    if legacy.is_dir() {
        for fname in ["meta_matrix.json", "prefs.json"] {
            let src = legacy.join(fname);
            let dst = dir.join(fname);
            if src.is_file() && !dst.exists() {
                let _ = std::fs::rename(&src, &dst).or_else(|_| {
                    std::fs::copy(&src, &dst).and_then(|_| std::fs::remove_file(&src))
                });
            } else if src.is_file() {
                let _ = std::fs::remove_file(&src);
            }
        }
        let _ = std::fs::remove_dir(&legacy);
    }
    dir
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
        .and_then(|b| serde_json::from_slice::<UserPrefs>(&b).ok())
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &UserPrefs) {
    let p = prefs_path();
    if let Ok(json) = serde_json::to_vec_pretty(prefs) {
        let _ = std::fs::write(p, json);
    }
}

pub fn load_hero_db() -> HeroDb {
    // Prefer refreshed local cache if valid and newer/matching schema
    if let Ok(bytes) = std::fs::read(local_matrix_path()) {
        if let Ok(db) = HeroDb::from_json(&bytes) {
            if db.matrix.heroes.len() >= 100 {
                return db;
            }
        }
    }
    HeroDb::from_json(EMBEDDED_META_JSON).expect("embedded meta_matrix.json must be valid")
}

pub fn save_local_matrix(matrix: &MetaMatrix) -> Result<(), String> {
    let bytes = serde_json::to_vec(matrix).map_err(|e| e.to_string())?;
    std::fs::write(local_matrix_path(), bytes).map_err(|e| e.to_string())
}

pub fn local_rpg_catalog_path() -> PathBuf {
    data_dir().join("rpg_catalog.json")
}

pub fn load_rpg_catalog() -> RpgCatalogDb {
    if let Ok(bytes) = std::fs::read(local_rpg_catalog_path()) {
        if let Ok(db) = RpgCatalogDb::from_json(&bytes) {
            if !db.catalog.heroes.is_empty() && lint_catalog(&db.catalog).is_empty() {
                return db;
            }
        }
    }
    RpgCatalogDb::from_json(EMBEDDED_RPG_CATALOG_JSON)
        .expect("embedded rpg_catalog.json must be valid")
}

pub fn save_local_rpg_catalog(catalog: &RpgCatalog) -> Result<(), String> {
    let violations = lint_catalog(catalog);
    if !violations.is_empty() {
        return Err(format!(
            "Refusing to cache rpg_catalog with {} copy_lint violation(s)",
            violations.len()
        ));
    }
    let bytes = serde_json::to_vec(catalog).map_err(|e| e.to_string())?;
    let dst = local_rpg_catalog_path();
    let tmp = dst.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dst).or_else(|_| {
        let res = std::fs::copy(&tmp, &dst).map(|_| ());
        let _ = std::fs::remove_file(&tmp);
        res
    }).map_err(|e| e.to_string())
}
