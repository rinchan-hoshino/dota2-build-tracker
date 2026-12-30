use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};

use crate::platform::to_wide_null;

pub const MAIN_CLASS_NAME: &str = "RinChan.DBT.MainWindow";
pub const WM_APP_ACTIVATE: u32 = WM_APP + 101;

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Option<Self> {
        let mutex_name = to_wide_null("Local\\DBT_Dota2BuildTracker_SingleInstance");
        unsafe {
            let handle = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                notify_existing_instance();
                return None;
            }
            Some(Self { handle })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Named handoff mutex held by the exiting old process until OS process termination.
pub fn update_handoff_mutex_name(pid: u32) -> String {
    format!("Local\\DBT_UpdateHandoff_{pid}")
}

/// Legacy v0.4.x handoff mutex name waited on alongside `update_handoff_mutex_name` so
/// in-place auto-updates from old `fulcrum.exe` -> `dbt.exe` wait cleanly without racing.
fn legacy_update_handoff_mutex_name(pid: u32) -> String {
    format!("Local\\Fulcrum_UpdateHandoff_{pid}")
}

/// If launched by the in-place self-updater with `--wait-pid <pid>`, wait up to 5 seconds
/// on the old process's kernel-owned handoff mutex until the old process terminates
/// (100% anti-cheat clean without opening any external process handle).
pub fn wait_for_old_process_if_requested(args: &[String]) {
    let Some(pos) = args.iter().position(|a| a == "--wait-pid") else {
        return;
    };
    let Some(pid) = args.get(pos + 1).and_then(|s| s.parse::<u32>().ok()) else {
        return;
    };
    if pid == 0 {
        return;
    }
    for raw_name in [
        update_handoff_mutex_name(pid),
        legacy_update_handoff_mutex_name(pid),
    ] {
        let name = to_wide_null(&raw_name);
        unsafe {
            if let Ok(handle) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) {
                if !handle.is_invalid() {
                    let _ = WaitForSingleObject(handle, 5_000);
                    let _ = ReleaseMutex(handle);
                    let _ = CloseHandle(handle);
                }
            }
        }
    }
}

fn notify_existing_instance() {
    let class = to_wide_null(MAIN_CLASS_NAME);
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_APP_ACTIVATE, WPARAM(0), LPARAM(0));
            }
        }
    }
}
