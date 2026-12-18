use crate::audio_watchdog::SharedAudioControl;
use crate::bluetooth::{BtSnapshot, DeviceConnStatus};
use crate::config::is_autostart_enabled;
use crate::i18n::Language;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_CHECKED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW, SetForegroundWindow,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TrackPopupMenu,
    WM_APP, WM_NULL,
};

pub const WM_TRAYICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1001;

pub const MENU_ID_OPEN_UI: usize = 2001;
pub const MENU_ID_REFRESH: usize = 2002;
pub const MENU_ID_TOGGLE_AUTO: usize = 2003;
pub const MENU_ID_TOGGLE_STARTUP: usize = 2004;
pub const MENU_ID_RESET_AUDIO: usize = 2005;
pub const MENU_ID_TOGGLE_MUTE: usize = 2013;
pub const MENU_ID_CHECK_UPDATE: usize = 2015;
pub const MENU_ID_EXIT: usize = 2099;
pub const MENU_ID_DEVICE_BASE: usize = 3000;
pub const MENU_ID_LANG_BASE: usize = 4000;

#[derive(Debug, Clone)]
pub enum TrayUpdateState {
    Idle,
    Checking,
    Installing,
    Available(String),
}

pub struct TrayManager {
    hwnd: HWND,
    icon_idle: HICON,
    icon_connected: HICON,
    added: bool,
}

impl TrayManager {
    pub fn new(hwnd: HWND, icon_idle: HICON, icon_connected: HICON) -> Self {
        let mut mgr = Self {
            hwnd,
            icon_idle,
            icon_connected,
            added: false,
        };
        mgr.register_or_update(false, "BTReceiver");
        mgr
    }

    pub fn re_add_after_explorer_restart(
        &mut self,
        snap: &BtSnapshot,
        audio_ctl: &SharedAudioControl,
    ) {
        self.added = false;
        self.sync_with_snapshot(snap, audio_ctl);
    }

    pub fn sync_with_snapshot(&mut self, snap: &BtSnapshot, audio_ctl: &SharedAudioControl) {
        let tr = snap.language.strings();
        let tip = if snap.any_connected {
            let pct = (audio_ctl.volume() * 100.0).round() as i32;
            let vol_str = if audio_ctl.is_muted() {
                tr.volume_muted.to_string()
            } else {
                format!("{}%", pct)
            };
            format!(
                "{}{} ({})",
                tr.tooltip_connected_prefix,
                snap.connected_names.join(", "),
                vol_str
            )
        } else if snap.auto_reconnect_enabled {
            tr.tooltip_waiting.to_string()
        } else {
            tr.tooltip_idle.to_string()
        };
        self.register_or_update(snap.any_connected, &tip);
    }

    fn register_or_update(&mut self, connected: bool, tooltip: &str) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_UID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: if connected {
                self.icon_connected
            } else {
                self.icon_idle
            },
            ..Default::default()
        };

        let mut wide: Vec<u16> = tooltip.encode_utf16().collect();
        let max_len = nid.szTip.len() - 1;
        if wide.len() > max_len {
            wide.truncate(max_len);
        }
        for (i, ch) in wide.into_iter().enumerate() {
            nid.szTip[i] = ch;
        }

        unsafe {
            if !self.added {
                self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            } else if !Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() {
                self.added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            }
        }
    }

    pub fn remove(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_UID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        self.remove();
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

pub fn show_language_dropdown(
    hwnd: HWND,
    screen_x: i32,
    screen_y: i32,
    current: Language,
) -> Option<Language> {
    unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return None;
        };

        for (idx, lang) in Language::ALL.iter().enumerate() {
            let flag = if *lang == current {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let wlbl = to_wide(lang.native_name());
            let _ = AppendMenuW(hmenu, flag, MENU_ID_LANG_BASE + idx, PCWSTR(wlbl.as_ptr()));
        }

        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_TOPALIGN | TPM_LEFTALIGN,
            screen_x,
            screen_y,
            0,
            hwnd,
            None,
        );
        let _ = DestroyMenu(hmenu);

        let id = cmd.0 as usize;
        if id >= MENU_ID_LANG_BASE && id < MENU_ID_LANG_BASE + Language::ALL.len() {
            Some(Language::ALL[id - MENU_ID_LANG_BASE])
        } else {
            None
        }
    }
}

pub fn show_tray_context_menu(
    hwnd: HWND,
    snap: &BtSnapshot,
    is_muted: bool,
    upd_state: &TrayUpdateState,
) -> usize {
    unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return 0;
        };

        let tr = snap.language.strings();

        let open_lbl = to_wide(tr.tray_open);
        let _ = AppendMenuW(hmenu, MF_STRING, MENU_ID_OPEN_UI, PCWSTR(open_lbl.as_ptr()));
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());

        if snap.devices.is_empty() {
            let empty_txt = if snap.bt_unavailable {
                tr.empty_bt_error
            } else {
                tr.empty_no_devices
            };
            let empty = to_wide(empty_txt);
            let _ = AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, PCWSTR(empty.as_ptr()));
        } else {
            for (idx, dev) in snap.devices.iter().enumerate() {
                if idx >= 50 {
                    break;
                }
                let (flag, label) = match dev.status {
                    DeviceConnStatus::Connected => (
                        MF_STRING | MF_CHECKED,
                        format!("{} ({})", dev.name, tr.status_connected),
                    ),
                    DeviceConnStatus::Connecting => (
                        MF_STRING | MF_GRAYED,
                        format!("{} ({})", dev.name, tr.status_connecting),
                    ),
                    DeviceConnStatus::WaitingAuto => (
                        MF_STRING | MF_UNCHECKED,
                        format!("{} ({})", dev.name, tr.chk_auto_short),
                    ),
                    DeviceConnStatus::PausedByUser => (
                        MF_STRING | MF_UNCHECKED,
                        format!("{} ({})", dev.name, tr.status_paused),
                    ),
                    DeviceConnStatus::Disconnected => (MF_STRING | MF_UNCHECKED, dev.name.clone()),
                };
                let wlabel = to_wide(&label);
                let _ = AppendMenuW(
                    hmenu,
                    flag,
                    MENU_ID_DEVICE_BASE + idx,
                    PCWSTR(wlabel.as_ptr()),
                );
            }
        }

        if snap.any_connected {
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());

            let mute_flag = if is_muted {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let mute_lbl = to_wide(tr.tray_mute_stream);
            let _ = AppendMenuW(
                hmenu,
                mute_flag,
                MENU_ID_TOGGLE_MUTE,
                PCWSTR(mute_lbl.as_ptr()),
            );

            let reset_lbl = to_wide(tr.tray_reset_audio);
            let _ = AppendMenuW(
                hmenu,
                MF_STRING,
                MENU_ID_RESET_AUDIO,
                PCWSTR(reset_lbl.as_ptr()),
            );
        }

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());

        let auto_flag = if snap.auto_reconnect_enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let auto_lbl = to_wide(tr.opt_auto_reconnect);
        let _ = AppendMenuW(
            hmenu,
            auto_flag,
            MENU_ID_TOGGLE_AUTO,
            PCWSTR(auto_lbl.as_ptr()),
        );

        let startup_flag = if is_autostart_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let startup_lbl = to_wide(tr.opt_start_with_windows);
        let _ = AppendMenuW(
            hmenu,
            startup_flag,
            MENU_ID_TOGGLE_STARTUP,
            PCWSTR(startup_lbl.as_ptr()),
        );

        if let Ok(hlang_menu) = CreatePopupMenu() {
            for (idx, lang) in Language::ALL.iter().enumerate() {
                let lflag = if *lang == snap.language {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING | MF_UNCHECKED
                };
                let wlang = to_wide(lang.native_name());
                let _ = AppendMenuW(
                    hlang_menu,
                    lflag,
                    MENU_ID_LANG_BASE + idx,
                    PCWSTR(wlang.as_ptr()),
                );
            }
            let lang_title = to_wide(tr.tray_language);
            let _ = AppendMenuW(
                hmenu,
                MF_POPUP,
                hlang_menu.0 as usize,
                PCWSTR(lang_title.as_ptr()),
            );
        }

        let refresh_lbl = to_wide(tr.btn_refresh);
        let _ = AppendMenuW(
            hmenu,
            MF_STRING,
            MENU_ID_REFRESH,
            PCWSTR(refresh_lbl.as_ptr()),
        );

        let (upd_flag, upd_text) = match upd_state {
            TrayUpdateState::Idle => (MF_STRING, tr.tray_check_update.to_string()),
            TrayUpdateState::Checking => (MF_STRING | MF_GRAYED, tr.tray_checking_update.to_string()),
            TrayUpdateState::Installing => (MF_STRING | MF_GRAYED, tr.tray_updating.to_string()),
            TrayUpdateState::Available(ver) => {
                if snap.language == Language::Japanese {
                    (MF_STRING, format!("v{ver} へ更新..."))
                } else {
                    (MF_STRING, format!("{}{ver}...", tr.tray_update_ready_prefix))
                }
            }
        };
        let upd_lbl = to_wide(&upd_text);
        let _ = AppendMenuW(
            hmenu,
            upd_flag,
            MENU_ID_CHECK_UPDATE,
            PCWSTR(upd_lbl.as_ptr()),
        );

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());

        let exit_lbl = to_wide(tr.tray_exit);
        let _ = AppendMenuW(hmenu, MF_STRING, MENU_ID_EXIT, PCWSTR(exit_lbl.as_ptr()));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);

        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );

        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);

        cmd.0 as usize
    }
}
