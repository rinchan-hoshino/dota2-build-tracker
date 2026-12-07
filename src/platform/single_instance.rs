use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};

use crate::platform::to_wide_null;

pub const MAIN_CLASS_NAME: &str = "RinChan.Fulcrum.MainWindow";
pub const WM_APP_ACTIVATE: u32 = WM_APP + 101;

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Option<Self> {
        let mutex_name = to_wide_null("Local\\Fulcrum_Dota2DraftAssistant_SingleInstance");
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
