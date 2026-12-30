use crate::core::gsi::{
    generate_gsi_cfg, has_gsi_launch_option, parse_library_folders_vdf, GSI_CFG_FILENAME, GSI_PORT,
    LEGACY_GSI_CFG_FILENAMES,
};
use crate::core::vision::{inspect_vpk_dir, VpkSummary};
use crate::platform::to_wide_null;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    REG_VALUE_TYPE,
};

#[derive(Debug, Clone, Default)]
pub struct SteamDiscovery {
    pub steam_path: Option<PathBuf>,
    pub dota_path: Option<PathBuf>,
    pub gsi_cfg_written: bool,
    pub gsi_cfg_path: Option<PathBuf>,
    pub has_launch_option: bool,
    pub vpk_summary: Option<VpkSummary>,
}

fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w = to_wide_null(subkey);
    let val_w = to_wide_null(value_name);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut data_type = REG_VALUE_TYPE(0);
        let mut cb_data: u32 = 0;
        let query_len = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut data_type),
            None,
            Some(&mut cb_data),
        );
        if query_len.is_err() || cb_data == 0 || data_type != REG_SZ {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; cb_data as usize];
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut data_type),
            Some(buf.as_mut_ptr()),
            Some(&mut cb_data),
        );
        let _ = RegCloseKey(hkey);
        if res.is_err() {
            return None;
        }
        let u16s: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&v| v != 0)
            .collect();
        Some(String::from_utf16_lossy(&u16s))
    }
}

pub fn discover_and_setup_steam() -> SteamDiscovery {
    let mut out = SteamDiscovery::default();

    let steam_str = read_hkcu_string("Software\\Valve\\Steam", "SteamPath")
        .or_else(|| read_hkcu_string("Software\\Valve\\Steam", "InstallPath"));
    let Some(steam_str) = steam_str else {
        return out;
    };
    let steam_root = PathBuf::from(steam_str.replace('/', "\\"));
    out.steam_path = Some(steam_root.clone());

    // Collect candidate Steam libraries: primary steam_root + all paths from libraryfolders.vdf
    let mut libs: Vec<PathBuf> = vec![steam_root.clone()];
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(content) = std::fs::read_to_string(&vdf_path) {
        for p in parse_library_folders_vdf(&content) {
            let pb = PathBuf::from(p);
            if !libs
                .iter()
                .any(|x| x.to_string_lossy().eq_ignore_ascii_case(&pb.to_string_lossy()))
            {
                libs.push(pb);
            }
        }
    }

    // Locate `steamapps\common\dota 2 beta`
    for lib in &libs {
        let candidate = lib.join("steamapps").join("common").join("dota 2 beta");
        if candidate.join("game").join("dota").is_dir() {
            out.dota_path = Some(candidate);
            break;
        }
    }

    // Ensure gamestate_integration_dbt.cfg is installed (never touches localconfig.vdf!)
    // Also remove legacy gamestate_integration_{fulcrum,dotabp}.cfg if present so Dota 2 never double-POSTs.
    if let Some(ref dota) = out.dota_path {
        let gsi_dir = dota
            .join("game")
            .join("dota")
            .join("cfg")
            .join("gamestate_integration");
        let _ = std::fs::create_dir_all(&gsi_dir);
        for legacy_name in LEGACY_GSI_CFG_FILENAMES {
            let legacy_cfg = gsi_dir.join(legacy_name);
            if legacy_cfg.exists() {
                let _ = std::fs::remove_file(&legacy_cfg);
            }
        }
        let cfg_path = gsi_dir.join(GSI_CFG_FILENAME);
        let desired = generate_gsi_cfg(GSI_PORT);
        let needs_write = std::fs::read_to_string(&cfg_path)
            .map(|cur| cur != desired)
            .unwrap_or(true);
        if needs_write {
            if std::fs::write(&cfg_path, &desired).is_ok() {
                out.gsi_cfg_written = true;
            }
        } else {
            out.gsi_cfg_written = true;
        }
        out.gsi_cfg_path = Some(cfg_path);

        // Verify local pak01_dir.vpk header & hero portrait entries (read-only)
        let vpk_path = dota.join("game").join("dota").join("pak01_dir.vpk");
        if let Ok(vpk_bytes) = read_vpk_header_and_tree(&vpk_path) {
            if let Ok(summary) = inspect_vpk_dir(&vpk_bytes) {
                out.vpk_summary = Some(summary);
            }
        }
    }

    // Read-only scan of userdata\*\config\localconfig.vdf for `-gamestateintegration`
    let userdata = steam_root.join("userdata");
    if let Ok(entries) = std::fs::read_dir(userdata) {
        for entry in entries.flatten() {
            let localcfg = entry.path().join("config").join("localconfig.vdf");
            if let Ok(content) = std::fs::read_to_string(localcfg) {
                if has_gsi_launch_option(&content) {
                    out.has_launch_option = true;
                    break;
                }
            }
        }
    }

    out
}

fn read_vpk_header_and_tree(path: &Path) -> Result<Vec<u8>, std::io::Error> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hdr = [0u8; 28];
    let n = f.read(&mut hdr)?;
    if n < 12 {
        return Ok(hdr[..n].to_vec());
    }
    let tree_size = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;
    let capped = tree_size.min(6 * 1024 * 1024); // Cap at 6 MB safety bound
    let mut rest = vec![0u8; capped];
    let m = f.read(&mut rest)?;
    let mut out = Vec::with_capacity(n + m);
    out.extend_from_slice(&hdr[..n]);
    out.extend_from_slice(&rest[..m]);
    Ok(out)
}
