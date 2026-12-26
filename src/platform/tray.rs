use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, LoadIconW, PostMessageW,
    SetForegroundWindow, TrackPopupMenu, HICON, IDI_APPLICATION, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, WM_APP,
    WM_NULL,
};

use crate::core::model::{AppMode, OpacityPreset};
use crate::core::ui_nav::{TrayCommand, TrayMenuSnapshot};
use crate::platform::to_wide_null;

pub const WM_APP_TRAY: u32 = WM_APP + 103;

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
        let tip = to_wide_null("Fulcrum Dota 2 排位 BP 实时助手");
        let n = tip.len().min(nid.szTip.len());
        nid.szTip[..n].copy_from_slice(&tip[..n]);

        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() };
        Self { hwnd, icon, added }
    }
}

/// Show the tray context menu WITHOUT holding any `RefCell` borrow on `AppState`.
/// Uses `TPM_RETURNCMD | TPM_NONOTIFY` so the selected command is returned synchronously after
/// the modal menu loop exits, preventing re-entrant `BorrowMutError` panics when background
/// timers / GSI / vision callbacks fire while the menu is open.
pub fn show_tray_context_menu(hwnd: HWND, snap: &TrayMenuSnapshot) -> Option<TrayCommand> {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return None;
        };
        let s_show = to_wide_null(if snap.visible {
            "隐藏悬浮窗 (Alt+B)"
        } else {
            "显示悬浮窗 (Alt+B)"
        });
        let s_collapse = to_wide_null(if snap.collapsed {
            "展开战术面板"
        } else {
            "折叠为状态条"
        });
        let s_mode_bp = to_wide_null("模式：排位 BP 助手");
        let s_mode_midway = to_wide_null("模式：迷乱奇境助手");
        let s_ct = to_wide_null("鼠标穿透 (Alt+T)");
        let s_op_std = to_wide_null(OpacityPreset::Standard.zh_menu_label());
        let s_op_light = to_wide_null(OpacityPreset::LightGlass.zh_menu_label());
        let s_op_trans = to_wide_null(OpacityPreset::Translucent.zh_menu_label());
        let s_refresh = to_wide_null("刷新高分局英雄数据");
        let s_clear = to_wide_null("清空本局阵容");
        let s_update = to_wide_null(&snap.update_label);
        let s_quit = to_wide_null("退出 Fulcrum");

        let _ = AppendMenuW(
            menu,
            MF_STRING,
            TrayCommand::ToggleShow.id(),
            PCWSTR(s_show.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            TrayCommand::ToggleCollapse.id(),
            PCWSTR(s_collapse.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let bp_flags = MF_STRING
            | if snap.app_mode == AppMode::DraftBp {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        let mw_flags = MF_STRING
            | if snap.app_mode == AppMode::Midway {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        let _ = AppendMenuW(
            menu,
            bp_flags,
            TrayCommand::SwitchToDraftBp.id(),
            PCWSTR(s_mode_bp.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            mw_flags,
            TrayCommand::SwitchToMidway.id(),
            PCWSTR(s_mode_midway.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let ct_flags = MF_STRING | if snap.click_through { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(
            menu,
            ct_flags,
            TrayCommand::ToggleClickThrough.id(),
            PCWSTR(s_ct.as_ptr()),
        );
        for (preset, cmd, label) in [
            (
                OpacityPreset::Standard,
                TrayCommand::OpacityStandard,
                &s_op_std,
            ),
            (
                OpacityPreset::LightGlass,
                TrayCommand::OpacityLight,
                &s_op_light,
            ),
            (
                OpacityPreset::Translucent,
                TrayCommand::OpacityTranslucent,
                &s_op_trans,
            ),
        ] {
            let flags = MF_STRING
                | if snap.opacity_preset == preset {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                };
            let _ = AppendMenuW(menu, flags, cmd.id(), PCWSTR(label.as_ptr()));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            TrayCommand::RefreshMeta.id(),
            PCWSTR(s_refresh.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            TrayCommand::ClearDraft.id(),
            PCWSTR(s_clear.as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            TrayCommand::CheckUpdate.id(),
            PCWSTR(s_update.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            TrayCommand::Quit.id(),
            PCWSTR(s_quit.as_ptr()),
        );

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let selected = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        // KB135788: force task switch so clicking outside cleanly dismisses future tray popups
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        let cmd_id = selected.0 as usize;
        if cmd_id == 0 {
            None
        } else {
            TrayCommand::from_id(cmd_id)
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
