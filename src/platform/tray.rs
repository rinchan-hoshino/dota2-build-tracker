use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadIconW,
    SetForegroundWindow, TrackPopupMenu, HICON, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_APP,
};

use crate::core::model::OpacityPreset;
use crate::core::updater::{UpdateState, CURRENT_VERSION};
use crate::platform::to_wide_null;

pub const WM_APP_TRAY: u32 = WM_APP + 103;
pub const CMD_TRAY_TOGGLE_SHOW: usize = 5001;
pub const CMD_TRAY_TOGGLE_COLLAPSE: usize = 5002;
pub const CMD_TRAY_REFRESH_META: usize = 5003;
pub const CMD_TRAY_CLEAR_DRAFT: usize = 5004;
pub const CMD_TRAY_QUIT: usize = 5005;
pub const CMD_TRAY_CHECK_UPDATE: usize = 5006;
pub const CMD_TRAY_TOGGLE_CLICK_THROUGH: usize = 5007;
pub const CMD_TRAY_OPACITY_STANDARD: usize = 5008;
pub const CMD_TRAY_OPACITY_LIGHT: usize = 5009;
pub const CMD_TRAY_OPACITY_TRANSLUCENT: usize = 5010;

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            LoadIconW(hinst, PCWSTR(1usize as *const u16))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default()
        };

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: icon,
            ..Default::default()
        };
        let tip = to_wide_null("Fulcrum Dota 2 实时助手");
        let n = tip.len().min(nid.szTip.len());
        nid.szTip[..n].copy_from_slice(&tip[..n]);

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, icon, added }
    }

    pub fn show_context_menu(
        &self,
        visible: bool,
        collapsed: bool,
        click_through: bool,
        opacity_preset: OpacityPreset,
        update_state: &UpdateState,
    ) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let s_show = to_wide_null(if visible {
                "隐藏悬浮窗 (Alt+B)"
            } else {
                "显示悬浮窗 (Alt+B)"
            });
            let s_collapse = to_wide_null(if collapsed {
                "展开战术面板"
            } else {
                "折叠为状态条"
            });
            let s_ct = to_wide_null("鼠标穿透 (Alt+T)");
            let s_op_std = to_wide_null(OpacityPreset::Standard.zh_menu_label());
            let s_op_light = to_wide_null(OpacityPreset::LightGlass.zh_menu_label());
            let s_op_trans = to_wide_null(OpacityPreset::Translucent.zh_menu_label());
            let s_refresh = to_wide_null("刷新高分局英雄数据");
            let s_clear = to_wide_null("清空本局阵容");
            let update_label = match update_state {
                UpdateState::Available(m) => {
                    format!("立即更新至 v{} (当前 v{CURRENT_VERSION})", m.version)
                }
                UpdateState::Downloading { .. } => format!(
                    "正在下载更新 {}% (当前 v{CURRENT_VERSION})",
                    update_state.progress_percent().unwrap_or(0)
                ),
                UpdateState::Checking => format!("正在检查更新 (当前 v{CURRENT_VERSION})"),
                _ => format!("检查更新 (当前 v{CURRENT_VERSION})"),
            };
            let s_update = to_wide_null(&update_label);
            let s_quit = to_wide_null("退出 Fulcrum");

            let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_TOGGLE_SHOW, PCWSTR(s_show.as_ptr()));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TRAY_TOGGLE_COLLAPSE,
                PCWSTR(s_collapse.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let ct_flags = MF_STRING | if click_through { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(
                menu,
                ct_flags,
                CMD_TRAY_TOGGLE_CLICK_THROUGH,
                PCWSTR(s_ct.as_ptr()),
            );
            for (preset, cmd, label) in [
                (OpacityPreset::Standard, CMD_TRAY_OPACITY_STANDARD, &s_op_std),
                (OpacityPreset::LightGlass, CMD_TRAY_OPACITY_LIGHT, &s_op_light),
                (OpacityPreset::Translucent, CMD_TRAY_OPACITY_TRANSLUCENT, &s_op_trans),
            ] {
                let flags = MF_STRING
                    | if opacity_preset == preset {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                let _ = AppendMenuW(menu, flags, cmd, PCWSTR(label.as_ptr()));
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TRAY_REFRESH_META,
                PCWSTR(s_refresh.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_CLEAR_DRAFT, PCWSTR(s_clear.as_ptr()));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_TRAY_CHECK_UPDATE,
                PCWSTR(s_update.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_QUIT, PCWSTR(s_quit.as_ptr()));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if !self.icon.0.is_null() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}
