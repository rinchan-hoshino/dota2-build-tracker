//! Windows native in-place self-updater (zero console flash, atomic MoveFileExW swap & rollback).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};
use windows::Win32::System::Threading::{
    CreateMutexW, CreateProcessW, GetCurrentProcessId, PROCESS_CREATION_FLAGS,
    PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::core::i18n::UiKey;
use crate::core::updater::{
    verify_downloaded_file, verify_manifest, ManifestCheckOutcome, ReleaseManifest,
    CURRENT_VERSION, LATEST_MANIFEST_URL, MAX_EXE_SIZE, RELEASE_PUBKEY,
};
use crate::platform::single_instance::update_handoff_mutex_name;
use crate::platform::to_wide_null;
use crate::platform::winhttp::{http_download_to_file, http_get_nocache};

pub const WM_APP_UPDATE_EVENT: u32 = WM_APP + 120;

pub enum UpdateEvent {
    CheckFinished {
        silent: bool,
        outcome: Result<Option<ReleaseManifest>, UiKey>,
    },
    DownloadProgress {
        received: u64,
        total: u64,
    },
    ReadyToInstall {
        manifest: ReleaseManifest,
        staged_path: PathBuf,
    },
    DownloadFailed {
        silent: bool,
        manifest: ReleaseManifest,
        err: UiKey,
    },
}

fn sibling_with_suffix(exe_path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = exe_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Silently remove any leftover `.old` or `.new` update staging artifacts (both `dbt.exe` and legacy `fulcrum.exe`).
pub fn cleanup_update_artifacts() {
    let Ok(cur) = std::env::current_exe() else {
        return;
    };
    for suffix in [".old", ".new"] {
        let p = sibling_with_suffix(&cur, suffix);
        if p.exists() {
            let _ = std::fs::remove_file(&p);
        }
    }
    if let Some(dir) = cur.parent() {
        for legacy in ["fulcrum.exe.old", "fulcrum.exe.new"] {
            let p = dir.join(legacy);
            if p.exists() {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

fn notify_ui(hwnd_raw: isize) {
    unsafe {
        let _ = PostMessageW(
            HWND(hwnd_raw as *mut _),
            WM_APP_UPDATE_EVENT,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

/// Spawn a background thread to check `latest.json` once (with cache-busting query & no-cache headers).
pub fn spawn_update_check(
    hwnd_raw: isize,
    tx: Sender<UpdateEvent>,
    delay_ms: u64,
    silent: bool,
) {
    std::thread::spawn(move || {
        if delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
        let outcome = check_for_update_now();
        let _ = tx.send(UpdateEvent::CheckFinished { silent, outcome });
        notify_ui(hwnd_raw);
    });
}

/// Spawn a non-blocking periodic background update checker: checks immediately after `initial_delay_ms`,
/// then re-checks `latest.json` every `interval` while the panel runs. Strictly check-only: never downloads
/// or restarts without explicit user click.
pub fn spawn_periodic_update_checker(
    hwnd_raw: isize,
    tx: Sender<UpdateEvent>,
    initial_delay_ms: u64,
    interval: Duration,
) {
    std::thread::spawn(move || {
        if initial_delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(initial_delay_ms));
        }
        loop {
            let outcome = check_for_update_now();
            if tx
                .send(UpdateEvent::CheckFinished {
                    silent: true,
                    outcome,
                })
                .is_err()
            {
                break;
            }
            notify_ui(hwnd_raw);
            std::thread::sleep(interval);
        }
    });
}

fn check_for_update_now() -> Result<Option<ReleaseManifest>, UiKey> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let url = format!("{LATEST_MANIFEST_URL}?_t={ts}");
    let resp = http_get_nocache(&url, 8_000).map_err(|_| UiKey::UpdateErrNetworkTimeout)?;
    if resp.status != 200 {
        return Err(UiKey::UpdateErrServiceUnavailable);
    }
    let manifest: ReleaseManifest = serde_json::from_slice(&resp.body)
        .map_err(|_| UiKey::UpdateVerifyFailed)?;
    match verify_manifest(&manifest, CURRENT_VERSION, &RELEASE_PUBKEY) {
        Ok(ManifestCheckOutcome::UpdateAvailable) => Ok(Some(manifest)),
        Ok(ManifestCheckOutcome::UpToDate) => Ok(None),
        Err(e) => Err(e.ui_key()),
    }
}

/// Stream-download the new executable to `<exe>.new` and verify size, PE `MZ`, and SHA-256.
pub fn spawn_update_download(
    hwnd_raw: isize,
    tx: Sender<UpdateEvent>,
    manifest: ReleaseManifest,
    silent: bool,
) {
    std::thread::spawn(move || {
        let cur = match std::env::current_exe() {
            Ok(p) => p,
            Err(_) => {
                let _ = tx.send(UpdateEvent::DownloadFailed {
                    silent,
                    manifest,
                    err: UiKey::UpdateErrLocateDir,
                });
                notify_ui(hwnd_raw);
                return;
            }
        };
        let staged = sibling_with_suffix(&cur, ".new");
        let _ = std::fs::remove_file(&staged);

        let tx_prog = tx.clone();
        let total_hint = manifest.exe_size;
        let dl = http_download_to_file(
            &manifest.exe_url,
            &staged,
            MAX_EXE_SIZE,
            30_000,
            move |received, total| {
                let _ = tx_prog.send(UpdateEvent::DownloadProgress {
                    received,
                    total: if total > 0 { total } else { total_hint },
                });
                notify_ui(hwnd_raw);
            },
        );
        if dl.is_err() {
            let _ = std::fs::remove_file(&staged);
            let _ = tx.send(UpdateEvent::DownloadFailed {
                silent,
                manifest,
                err: UiKey::UpdateDownloadFailed,
            });
            notify_ui(hwnd_raw);
            return;
        }

        if let Err(e) = verify_downloaded_file(&staged, manifest.exe_size, &manifest.exe_sha256) {
            let _ = std::fs::remove_file(&staged);
            let _ = tx.send(UpdateEvent::DownloadFailed {
                silent,
                manifest,
                err: e.ui_key(),
            });
            notify_ui(hwnd_raw);
            return;
        }

        let _ = tx.send(UpdateEvent::ReadyToInstall {
            manifest,
            staged_path: staged,
        });
        notify_ui(hwnd_raw);
    });
}

fn move_file_replace(src: &Path, dst: &Path) -> Result<(), String> {
    let src_w = to_wide_null(&src.to_string_lossy());
    let dst_w = to_wide_null(&dst.to_string_lossy());
    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING,
        )
        .map_err(|e| format!("MoveFileExW failed: {e}"))
    }
}

/// Atomically swap the running executable with `staged_new`, release the single-instance mutex,
/// and launch the updated binary with `--wait-pid <self_pid>` (no console window).
/// Rolls back cleanly to the original binary on any failure.
pub fn apply_staged_update_and_relaunch<F>(
    staged_new: &Path,
    release_guard: F,
) -> Result<(), UiKey>
where
    F: FnOnce(),
{
    let cur = std::env::current_exe().map_err(|_| UiKey::UpdateErrLocateDir)?;
    let old = sibling_with_suffix(&cur, ".old");
    let _ = std::fs::remove_file(&old);

    // 1. Move currently running exe -> .old
    if move_file_replace(&cur, &old).is_err() {
        let _ = std::fs::remove_file(staged_new);
        return Err(UiKey::UpdateErrSwapFailed);
    }

    // 2. Move staged .new -> current exe (rollback immediately if this fails)
    if move_file_replace(staged_new, &cur).is_err() {
        let _ = move_file_replace(&old, &cur);
        let _ = std::fs::remove_file(staged_new);
        return Err(UiKey::UpdateErrSwapFailed);
    }

    // 3. Create an owned kernel handoff mutex that stays locked until this process terminates,
    //    then release the single-instance mutex so the new process can take ownership.
    let self_pid = unsafe { GetCurrentProcessId() };
    let handoff_name = to_wide_null(&update_handoff_mutex_name(self_pid));
    let handoff_handle = unsafe { CreateMutexW(None, true, PCWSTR(handoff_name.as_ptr())).ok() };
    release_guard();

    // 4. Launch updated executable directly via CreateProcessW (no cmd.exe flash)
    let exe_str = cur.to_string_lossy();
    let mut cmd_w = to_wide_null(&format!("\"{exe_str}\" --wait-pid {self_pid}"));
    let app_w = to_wide_null(&exe_str);
    let cwd_w = std::env::current_dir()
        .ok()
        .map(|d| to_wide_null(&d.to_string_lossy()));

    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    let launched = unsafe {
        CreateProcessW(
            PCWSTR(app_w.as_ptr()),
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            cwd_w
                .as_ref()
                .map(|w| PCWSTR(w.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            &si,
            &mut pi,
        )
    };

    if launched.is_err() {
        // Release handoff mutex and rollback binary swap on launch failure
        if let Some(h) = handoff_handle {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        let _ = std::fs::remove_file(&cur);
        let _ = move_file_replace(&old, &cur);
        return Err(UiKey::UpdateErrLaunchFailed);
    }

    // Intentionally keep `handoff_handle` open until this process exits so the OS kernel
    // signals the child's WaitForSingleObject the exact moment this process terminates.
    let _ = handoff_handle;

    unsafe {
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
    }
    Ok(())
}
