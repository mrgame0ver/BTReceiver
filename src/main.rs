#![windows_subsystem = "windows"]

mod audio_watchdog;
mod bluetooth;
mod config;
mod i18n;
mod icon;
mod media_control;
mod tray;

use bluetooth::{BtCommand, BtController, BtSnapshot, DeviceConnStatus, WM_BT_UPDATED};
use config::{
    is_autostart_enabled, is_system_light_theme, set_autostart_enabled,
    sync_autostart_path_if_enabled,
};
use i18n::Language;
use icon::create_status_icon;
use media_control::MediaAction;
use std::cell::RefCell;
use tray::{
    MENU_ID_DEVICE_BASE, MENU_ID_EXIT, MENU_ID_LANG_BASE, MENU_ID_MEDIA_NEXT,
    MENU_ID_MEDIA_PLAY_PAUSE, MENU_ID_MEDIA_PREV, MENU_ID_OPEN_UI, MENU_ID_REFRESH,
    MENU_ID_RESET_AUDIO, MENU_ID_TOGGLE_AUTO, MENU_ID_TOGGLE_HOTKEYS, MENU_ID_TOGGLE_MUTE,
    MENU_ID_TOGGLE_STARTUP, TrayManager, WM_TRAYICON, show_language_dropdown,
    show_tray_context_menu,
};
use windows::core::w;
use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, ClientToScreen,
    CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FW_NORMAL,
    FW_SEMIBOLD, FillRect, GetStockObject, HDC, HGDIOBJ, IntersectClipRect, InvalidateRect,
    LineTo, MoveToEx, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, Polygon, RestoreDC,
    RoundRect, SRCCOPY, SaveDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture,
    UnregisterHotKey, VK_DOWN, VK_LEFT, VK_M, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, FindWindowW, GetClientRect, GetMessageW, HWND_TOP, IDC_ARROW, IsIconic,
    IsWindowVisible, LoadCursorW, MB_ICONERROR, MB_OK, MSG, MessageBoxW, PBT_APMRESUMEAUTOMATIC,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SIZE_MINIMIZED,
    SPI_GETWORKAREA, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WM_CONTEXTMENU, WM_CREATE,
    WM_DESTROY, WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_HOTKEY, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_POWERBROADCAST, WM_RBUTTONUP,
    WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WNDCLASSEXW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU,
};

const HOTKEY_PLAY_PAUSE: i32 = 9101;
const HOTKEY_NEXT_TRACK: i32 = 9102;
const HOTKEY_PREV_TRACK: i32 = 9103;
const HOTKEY_VOL_UP: i32 = 9104;
const HOTKEY_VOL_DOWN: i32 = 9105;
const HOTKEY_MUTE_TOGGLE: i32 = 9106;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[derive(Clone, Copy)]
struct ThemePalette {
    win_bg: COLORREF,
    panel_bg: COLORREF,
    border: COLORREF,
    divider: COLORREF,
    text_primary: COLORREF,
    text_secondary: COLORREF,
    text_disabled: COLORREF,
    text_connected: COLORREF,
    btn_bg: COLORREF,
    btn_hover: COLORREF,
    btn_pressed: COLORREF,
    btn_border: COLORREF,
    chk_bg: COLORREF,
    chk_border: COLORREF,
    accent: COLORREF,
    slider_track: COLORREF,
    slider_thumb: COLORREF,
}

impl ThemePalette {
    fn from_system(light: bool) -> Self {
        if light {
            Self {
                win_bg: rgb(243, 243, 243),
                panel_bg: rgb(255, 255, 255),
                border: rgb(214, 214, 214),
                divider: rgb(234, 234, 234),
                text_primary: rgb(24, 24, 24),
                text_secondary: rgb(108, 108, 108),
                text_disabled: rgb(172, 172, 172),
                text_connected: rgb(16, 124, 65),
                btn_bg: rgb(250, 250, 250),
                btn_hover: rgb(238, 238, 238),
                btn_pressed: rgb(226, 226, 226),
                btn_border: rgb(200, 200, 200),
                chk_bg: rgb(255, 255, 255),
                chk_border: rgb(150, 150, 150),
                accent: rgb(0, 103, 192),
                slider_track: rgb(220, 220, 220),
                slider_thumb: rgb(0, 103, 192),
            }
        } else {
            Self {
                win_bg: rgb(32, 32, 32),
                panel_bg: rgb(43, 43, 43),
                border: rgb(62, 62, 62),
                divider: rgb(54, 54, 54),
                text_primary: rgb(240, 240, 240),
                text_secondary: rgb(156, 156, 156),
                text_disabled: rgb(98, 98, 98),
                text_connected: rgb(108, 203, 95),
                btn_bg: rgb(54, 54, 54),
                btn_hover: rgb(66, 66, 66),
                btn_pressed: rgb(46, 46, 46),
                btn_border: rgb(76, 76, 76),
                chk_bg: rgb(38, 38, 38),
                chk_border: rgb(120, 120, 120),
                accent: rgb(0, 120, 212),
                slider_track: rgb(68, 68, 68),
                slider_thumb: rgb(76, 194, 255),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HitZone {
    None,
    LangBtn,
    RefreshBtn,
    DeviceActionBtn(usize),
    DeviceAutoChk(usize),
    MediaPrevBtn,
    MediaPlayPauseBtn,
    MediaNextBtn,
    MuteBtn,
    VolumeSlider,
    ToggleGlobalAuto,
    ToggleGlobalHotkeys,
    ToggleStartupWin,
}

#[derive(Clone)]
struct HitRect {
    rect: RECT,
    zone: HitZone,
}

impl HitRect {
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.rect.left && x < self.rect.right && y >= self.rect.top && y < self.rect.bottom
    }
}

struct UiApp {
    bt: BtController,
    tray: Option<TrayManager>,
    icon_idle: windows::Win32::UI::WindowsAndMessaging::HICON,
    icon_connected: windows::Win32::UI::WindowsAndMessaging::HICON,
    msg_taskbar_created: u32,
    msg_show_existing: u32,
    hit_rects: Vec<HitRect>,
    lang_btn_rect: RECT,
    media_panel_rect: RECT,
    slider_track_rect: RECT,
    dragging_volume: bool,
    hotkeys_registered: bool,
    hover_zone: HitZone,
    pressed_zone: HitZone,
    last_mouse_pt: POINT,
    scroll_offset: i32,
    max_scroll: i32,
    autostart_cached: bool,
    light_theme: bool,
    allow_real_quit: bool,
}

thread_local! {
    static APP_STATE: RefCell<Option<UiApp>> = const { RefCell::new(None) };
}

fn scale_px(val: i32, dpi: u32) -> i32 {
    ((val as i64 * dpi as i64 + 48) / 96) as i32
}

fn sync_global_hotkeys(hwnd: HWND, should_enable: bool, currently_registered: &mut bool) {
    unsafe {
        if should_enable && !*currently_registered {
            let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let _ = RegisterHotKey(hwnd, HOTKEY_PLAY_PAUSE, mods, VK_SPACE.0 as u32);
            let _ = RegisterHotKey(hwnd, HOTKEY_NEXT_TRACK, mods, VK_RIGHT.0 as u32);
            let _ = RegisterHotKey(hwnd, HOTKEY_PREV_TRACK, mods, VK_LEFT.0 as u32);
            let _ = RegisterHotKey(hwnd, HOTKEY_VOL_UP, mods, VK_UP.0 as u32);
            let _ = RegisterHotKey(hwnd, HOTKEY_VOL_DOWN, mods, VK_DOWN.0 as u32);
            let _ = RegisterHotKey(hwnd, HOTKEY_MUTE_TOGGLE, mods, VK_M.0 as u32);
            *currently_registered = true;
        } else if !should_enable && *currently_registered {
            for id in [
                HOTKEY_PLAY_PAUSE,
                HOTKEY_NEXT_TRACK,
                HOTKEY_PREV_TRACK,
                HOTKEY_VOL_UP,
                HOTKEY_VOL_DOWN,
                HOTKEY_MUTE_TOGGLE,
            ] {
                let _ = UnregisterHotKey(hwnd, id);
            }
            *currently_registered = false;
        }
    }
}

fn apply_window_theme(hwnd: HWND, light: bool) {
    unsafe {
        let dark_mode: i32 = if light { 0 } else { 1 };
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        )
        .is_err()
        {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(19),
                &dark_mode as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }
        let corner_pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const _,
            std::mem::size_of_val(&corner_pref) as u32,
        );
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let msg_show_existing = unsafe { RegisterWindowMessageW(w!("BTReceiver_ShowExisting")) };

    let _single_mutex = unsafe {
        let m = CreateMutexW(None, true, w!("Local\\BTReceiver_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing_hwnd) = FindWindowW(w!("BTReceiverWndClass"), None) {
                let _ = PostMessageW(existing_hwnd, msg_show_existing, WPARAM(0), LPARAM(0));
            }
            return;
        }
        m
    };

    sync_autostart_path_if_enabled();

    let start_in_tray = std::env::args().any(|a| a == "--tray" || a == "--minimized" || a == "-m");

    let msg_taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let icon_idle = create_status_icon(false);
    let icon_connected = create_status_icon(true);
    let light_theme = is_system_light_theme();

    let bt = BtController::spawn();

    APP_STATE.with(|cell| {
        *cell.borrow_mut() = Some(UiApp {
            bt,
            tray: None,
            icon_idle,
            icon_connected,
            msg_taskbar_created,
            msg_show_existing,
            hit_rects: Vec::new(),
            lang_btn_rect: RECT::default(),
            media_panel_rect: RECT::default(),
            slider_track_rect: RECT::default(),
            dragging_volume: false,
            hotkeys_registered: false,
            hover_zone: HitZone::None,
            pressed_zone: HitZone::None,
            last_mouse_pt: POINT::default(),
            scroll_offset: 0,
            max_scroll: 0,
            autostart_cached: is_autostart_enabled(),
            light_theme,
            allow_real_quit: false,
        });
    });

    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("BTReceiverWndClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hIcon: icon_idle,
            hIconSm: icon_idle,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };

        RegisterClassExW(&wc);

        let mut work_area = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work_area as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );

        let init_w = 356;
        let init_h = 394;
        let pos_x = (work_area.right - init_w - 12).max(work_area.left + 8);
        let pos_y = (work_area.bottom - init_h - 12).max(work_area.top + 8);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("BTReceiver"),
            style,
            pos_x,
            pos_y,
            init_w,
            init_h,
            None,
            None,
            hinstance,
            None,
        ) {
            Ok(h) => h,
            Err(_) => {
                let _ = MessageBoxW(
                    None,
                    w!("Failed to initialize BTReceiver window."),
                    w!("BTReceiver"),
                    MB_OK | MB_ICONERROR,
                );
                return;
            }
        };

        apply_window_theme(hwnd, light_theme);

        let dpi = GetDpiForWindow(hwnd);
        if dpi > 0 && dpi != 96 {
            let sw = scale_px(init_w, dpi);
            let sh = scale_px(init_h, dpi);
            let sx = (work_area.right - sw - scale_px(12, dpi)).max(work_area.left + 8);
            let sy = (work_area.bottom - sh - scale_px(12, dpi)).max(work_area.top + 8);
            let _ = SetWindowPos(hwnd, HWND_TOP, sx, sy, sw, sh, SWP_NOZORDER | SWP_NOACTIVATE);
        }

        if start_in_tray {
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = DestroyIcon(icon_idle);
        let _ = DestroyIcon(icon_connected);
    }
}

fn show_and_focus_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn toggle_window_visibility(hwnd: HWND) {
    unsafe {
        if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else {
            show_and_focus_window(hwnd);
        }
    }
}

fn volume_from_slider_x(track: RECT, mouse_x: i32) -> f32 {
    let span = (track.right - track.left).max(1) as f32;
    ((mouse_x - track.left) as f32 / span).clamp(0.0, 1.0)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mut is_taskbar_recreated = false;
    let mut is_show_existing = false;
    APP_STATE.with(|cell| {
        if let Ok(opt) = cell.try_borrow() {
            if let Some(app) = opt.as_ref() {
                if app.msg_taskbar_created != 0 && msg == app.msg_taskbar_created {
                    is_taskbar_recreated = true;
                } else if app.msg_show_existing != 0 && msg == app.msg_show_existing {
                    is_show_existing = true;
                }
            }
        }
    });

    if is_taskbar_recreated {
        APP_STATE.with(|cell| {
            if let Ok(mut opt) = cell.try_borrow_mut() {
                if let Some(app) = opt.as_mut() {
                    let snap = app
                        .bt
                        .snapshot
                        .lock()
                        .map(|s| s.clone())
                        .unwrap_or_default();
                    if let Some(tray) = app.tray.as_mut() {
                        tray.re_add_after_explorer_restart(&snap);
                    }
                }
            }
        });
        return LRESULT(0);
    }

    if is_show_existing {
        show_and_focus_window(hwnd);
        return LRESULT(0);
    }

    match msg {
        WM_CREATE => {
            let icons_and_snap = APP_STATE.with(|cell| {
                if let Ok(opt) = cell.try_borrow() {
                    if let Some(app) = opt.as_ref() {
                        let snap = app
                            .bt
                            .snapshot
                            .lock()
                            .map(|s| s.clone())
                            .unwrap_or_default();
                        return Some((app.icon_idle, app.icon_connected, snap, app.bt.tx.clone()));
                    }
                }
                None
            });

            if let Some((icon_idle, icon_connected, snap, tx)) = icons_and_snap {
                let mut tray = TrayManager::new(hwnd, icon_idle, icon_connected);
                tray.sync_with_snapshot(&snap);
                let mut hk_reg = false;
                sync_global_hotkeys(hwnd, snap.global_hotkeys_enabled, &mut hk_reg);
                APP_STATE.with(|cell| {
                    if let Ok(mut opt) = cell.try_borrow_mut() {
                        if let Some(app) = opt.as_mut() {
                            app.tray = Some(tray);
                            app.hotkeys_registered = hk_reg;
                        }
                    }
                });
                let _ = tx.send(BtCommand::SetNotifyHwnd(hwnd.0 as isize));
            }
            LRESULT(0)
        }

        WM_HOTKEY => {
            if let Some(tx) = clone_bt_tx() {
                match wparam.0 as i32 {
                    HOTKEY_PLAY_PAUSE => {
                        let _ = tx.send(BtCommand::MediaControl(MediaAction::PlayPause));
                    }
                    HOTKEY_NEXT_TRACK => {
                        let _ = tx.send(BtCommand::MediaControl(MediaAction::Next));
                    }
                    HOTKEY_PREV_TRACK => {
                        let _ = tx.send(BtCommand::MediaControl(MediaAction::Previous));
                    }
                    HOTKEY_VOL_UP => {
                        let _ = tx.send(BtCommand::AdjustStreamVolume(0.05));
                    }
                    HOTKEY_VOL_DOWN => {
                        let _ = tx.send(BtCommand::AdjustStreamVolume(-0.05));
                    }
                    HOTKEY_MUTE_TOGGLE => {
                        let _ = tx.send(BtCommand::ToggleStreamMute);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }

        WM_BT_UPDATED => {
            let mut icon_to_set = None;
            let mut hk_sync: Option<(bool, bool)> = None;
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        let snap = app
                            .bt
                            .snapshot
                            .lock()
                            .map(|s| s.clone())
                            .unwrap_or_default();
                        if let Some(tray) = app.tray.as_mut() {
                            tray.sync_with_snapshot(&snap);
                        }
                        icon_to_set = Some(if snap.any_connected {
                            app.icon_connected
                        } else {
                            app.icon_idle
                        });
                        if app.hotkeys_registered != snap.global_hotkeys_enabled {
                            hk_sync = Some((snap.global_hotkeys_enabled, app.hotkeys_registered));
                        }
                    }
                }
            });
            if let Some((want_hk, mut cur_reg)) = hk_sync {
                sync_global_hotkeys(hwnd, want_hk, &mut cur_reg);
                APP_STATE.with(|cell| {
                    if let Ok(mut opt) = cell.try_borrow_mut() {
                        if let Some(app) = opt.as_mut() {
                            app.hotkeys_registered = cur_reg;
                        }
                    }
                });
            }
            if let Some(ic) = icon_to_set {
                let _ = PostMessageW(hwnd, WM_SETICON, WPARAM(0), LPARAM(ic.0 as isize));
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }

        WM_SETTINGCHANGE => {
            let light = is_system_light_theme();
            let mut changed = false;
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        if app.light_theme != light {
                            app.light_theme = light;
                            changed = true;
                        }
                    }
                }
            });
            if changed {
                apply_window_theme(hwnd, light);
                let _ = InvalidateRect(hwnd, None, false);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_POWERBROADCAST => {
            if wparam.0 as u32 == PBT_APMRESUMEAUTOMATIC {
                if let Some(tx) = clone_bt_tx() {
                    let _ = tx.send(BtCommand::WakeFromSuspend);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_DPICHANGED => {
            let suggested = lparam.0 as *const RECT;
            if !suggested.is_null() {
                let r = &*suggested;
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }

        WM_SIZE => {
            if wparam.0 as u32 == SIZE_MINIMIZED {
                let _ = ShowWindow(hwnd, SW_HIDE);
                return LRESULT(0);
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }

        WM_CLOSE => {
            let real_quit = APP_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|opt| opt.as_ref().map(|a| a.allow_real_quit))
                    .unwrap_or(false)
            });
            if real_quit {
                let _ = DestroyWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }

        WM_TRAYICON => {
            let mouse_msg = (lparam.0 & 0xFFFF) as u32;
            match mouse_msg {
                WM_LBUTTONUP => {
                    toggle_window_visibility(hwnd);
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if let Some(snap) = clone_bt_snapshot() {
                        let cmd = show_tray_context_menu(hwnd, &snap);
                        handle_tray_command(hwnd, cmd, &snap);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_ERASEBKGND => LRESULT(1),

        WM_MOUSEMOVE => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            let mut drag_vol: Option<f32> = None;
            let changed = APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        app.last_mouse_pt = POINT { x, y };
                        if app.dragging_volume {
                            drag_vol = Some(volume_from_slider_x(app.slider_track_rect, x));
                            return true;
                        }
                        let mut found = HitZone::None;
                        for hr in &app.hit_rects {
                            if hr.contains(x, y) {
                                found = hr.zone.clone();
                                break;
                            }
                        }
                        if found != app.hover_zone {
                            app.hover_zone = found;
                            return true;
                        }
                    }
                }
                false
            });
            if let Some(v) = drag_vol {
                if let Some(tx) = clone_bt_tx() {
                    let _ = tx.send(BtCommand::SetStreamVolume(v));
                }
            }
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let dpi = GetDpiForWindow(hwnd).max(96);
            let step = scale_px(32, dpi);

            let mut adjust_vol: Option<f32> = None;
            let changed = APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        let mx = app.last_mouse_pt.x;
                        let my = app.last_mouse_pt.y;
                        // Nếu con trỏ đang đặt trên khung Media/Volume thì cuộn chuột sẽ tăng/giảm âm lượng điện thoại
                        if mx >= app.media_panel_rect.left
                            && mx < app.media_panel_rect.right
                            && my >= app.media_panel_rect.top
                            && my < app.media_panel_rect.bottom
                        {
                            if delta > 0 {
                                adjust_vol = Some(0.05);
                            } else if delta < 0 {
                                adjust_vol = Some(-0.05);
                            }
                            return false;
                        }

                        let old = app.scroll_offset;
                        if delta > 0 {
                            app.scroll_offset = (app.scroll_offset - step).max(0);
                        } else if delta < 0 {
                            app.scroll_offset = (app.scroll_offset + step).min(app.max_scroll);
                        }
                        return app.scroll_offset != old;
                    }
                }
                false
            });

            if let Some(dv) = adjust_vol {
                if let Some(tx) = clone_bt_tx() {
                    let _ = tx.send(BtCommand::AdjustStreamVolume(dv));
                }
            } else if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }

        WM_LBUTTONDOWN => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            let _ = SetCapture(hwnd);
            let mut immediate_vol: Option<f32> = None;
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        let mut found = HitZone::None;
                        for hr in &app.hit_rects {
                            if hr.contains(x, y) {
                                found = hr.zone.clone();
                                break;
                            }
                        }
                        if found == HitZone::VolumeSlider {
                            app.dragging_volume = true;
                            immediate_vol = Some(volume_from_slider_x(app.slider_track_rect, x));
                        }
                        app.pressed_zone = found;
                    }
                }
            });
            if let Some(v) = immediate_vol {
                if let Some(tx) = clone_bt_tx() {
                    let _ = tx.send(BtCommand::SetStreamVolume(v));
                }
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }

        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;

            let clicked_zone = APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        let was_dragging = std::mem::replace(&mut app.dragging_volume, false);
                        let pressed = std::mem::replace(&mut app.pressed_zone, HitZone::None);
                        if was_dragging {
                            return HitZone::None;
                        }
                        for hr in &app.hit_rects {
                            if hr.contains(x, y) && hr.zone == pressed {
                                return pressed;
                            }
                        }
                    }
                }
                HitZone::None
            });

            if clicked_zone != HitZone::None {
                handle_ui_click(hwnd, clicked_zone);
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }

        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_window(hwnd, hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_ENDSESSION => {
            if wparam.0 != 0 {
                let cleanup = APP_STATE.with(|cell| {
                    cell.try_borrow_mut()
                        .ok()
                        .and_then(|mut opt| opt.take())
                });
                if let Some(mut app) = cleanup {
                    let mut reg = app.hotkeys_registered;
                    sync_global_hotkeys(hwnd, false, &mut reg);
                    if let Some(mut tray) = app.tray.take() {
                        tray.remove();
                    }
                    app.bt.shutdown();
                }
            }
            LRESULT(0)
        }

        WM_DESTROY => {
            let cleanup = APP_STATE.with(|cell| {
                cell.try_borrow_mut()
                    .ok()
                    .and_then(|mut opt| opt.take())
            });
            if let Some(mut app) = cleanup {
                let mut reg = app.hotkeys_registered;
                sync_global_hotkeys(hwnd, false, &mut reg);
                if let Some(mut tray) = app.tray.take() {
                    tray.remove();
                }
                app.bt.shutdown();
            }
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn clone_bt_tx() -> Option<std::sync::mpsc::Sender<BtCommand>> {
    APP_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|opt| opt.as_ref().map(|a| a.bt.tx.clone()))
    })
}

fn clone_bt_snapshot() -> Option<BtSnapshot> {
    APP_STATE.with(|cell| {
        cell.try_borrow().ok().and_then(|opt| {
            opt.as_ref().map(|app| {
                app.bt
                    .snapshot
                    .lock()
                    .map(|s| s.clone())
                    .unwrap_or_default()
            })
        })
    })
}

fn handle_tray_command(hwnd: HWND, cmd: usize, snap: &BtSnapshot) {
    match cmd {
        0 => {}
        MENU_ID_OPEN_UI => {
            show_and_focus_window(hwnd);
        }
        MENU_ID_REFRESH => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::RefreshDevices);
            }
        }
        MENU_ID_MEDIA_PLAY_PAUSE => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::MediaControl(MediaAction::PlayPause));
            }
        }
        MENU_ID_MEDIA_NEXT => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::MediaControl(MediaAction::Next));
            }
        }
        MENU_ID_MEDIA_PREV => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::MediaControl(MediaAction::Previous));
            }
        }
        MENU_ID_TOGGLE_MUTE => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::ToggleStreamMute);
            }
        }
        MENU_ID_RESET_AUDIO => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::ResetActiveAudio);
            }
        }
        MENU_ID_TOGGLE_AUTO => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::SetGlobalAutoReconnect(!snap.auto_reconnect_enabled));
            }
        }
        MENU_ID_TOGGLE_HOTKEYS => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::SetGlobalHotkeys(!snap.global_hotkeys_enabled));
            }
        }
        MENU_ID_TOGGLE_STARTUP => {
            let next = !is_autostart_enabled();
            let _ = set_autostart_enabled(next);
            let now_on = is_autostart_enabled();
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        app.autostart_cached = now_on;
                    }
                }
            });
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        MENU_ID_EXIT => {
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        app.allow_real_quit = true;
                    }
                }
            });
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        id if id >= MENU_ID_LANG_BASE && id < MENU_ID_LANG_BASE + Language::ALL.len() => {
            let lang = Language::ALL[id - MENU_ID_LANG_BASE];
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::SetLanguage(lang));
            }
        }
        id if id >= MENU_ID_DEVICE_BASE && id < MENU_ID_LANG_BASE => {
            let idx = id - MENU_ID_DEVICE_BASE;
            if let (Some(dev), Some(tx)) = (snap.devices.get(idx), clone_bt_tx()) {
                if dev.status == DeviceConnStatus::Connected {
                    let _ = tx.send(BtCommand::DisconnectDevice(dev.id.clone()));
                } else {
                    let _ = tx.send(BtCommand::ConnectDevice(dev.id.clone()));
                }
            }
        }
        _ => {}
    }
}

fn handle_ui_click(hwnd: HWND, zone: HitZone) {
    match zone {
        HitZone::None | HitZone::VolumeSlider => {}
        HitZone::LangBtn => {
            let info = APP_STATE.with(|cell| {
                cell.try_borrow().ok().and_then(|opt| {
                    opt.as_ref().map(|app| {
                        let lang = app
                            .bt
                            .snapshot
                            .lock()
                            .map(|s| s.language)
                            .unwrap_or_default();
                        (app.lang_btn_rect, lang)
                    })
                })
            });

            if let Some((btn_rc, current_lang)) = info {
                let mut pt = POINT {
                    x: btn_rc.left,
                    y: btn_rc.bottom + 2,
                };
                unsafe {
                    let _ = ClientToScreen(hwnd, &mut pt);
                }
                if let Some(chosen) = show_language_dropdown(hwnd, pt.x, pt.y, current_lang) {
                    if let Some(tx) = clone_bt_tx() {
                        let _ = tx.send(BtCommand::SetLanguage(chosen));
                    }
                }
            }
        }
        HitZone::RefreshBtn => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::RefreshDevices);
            }
        }
        HitZone::MediaPrevBtn => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::MediaControl(MediaAction::Previous));
            }
        }
        HitZone::MediaPlayPauseBtn => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::MediaControl(MediaAction::PlayPause));
            }
        }
        HitZone::MediaNextBtn => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::MediaControl(MediaAction::Next));
            }
        }
        HitZone::MuteBtn => {
            if let Some(tx) = clone_bt_tx() {
                let _ = tx.send(BtCommand::ToggleStreamMute);
            }
        }
        HitZone::DeviceActionBtn(idx) => {
            if let (Some(snap), Some(tx)) = (clone_bt_snapshot(), clone_bt_tx()) {
                if let Some(dev) = snap.devices.get(idx) {
                    if dev.status == DeviceConnStatus::Connected {
                        let _ = tx.send(BtCommand::DisconnectDevice(dev.id.clone()));
                    } else if dev.status != DeviceConnStatus::Connecting {
                        let _ = tx.send(BtCommand::ConnectDevice(dev.id.clone()));
                    }
                }
            }
        }
        HitZone::DeviceAutoChk(idx) => {
            if let (Some(snap), Some(tx)) = (clone_bt_snapshot(), clone_bt_tx()) {
                if let Some(dev) = snap.devices.get(idx) {
                    let _ = tx.send(BtCommand::ToggleDeviceAuto(dev.id.clone()));
                }
            }
        }
        HitZone::ToggleGlobalAuto => {
            if let (Some(snap), Some(tx)) = (clone_bt_snapshot(), clone_bt_tx()) {
                let _ = tx.send(BtCommand::SetGlobalAutoReconnect(!snap.auto_reconnect_enabled));
            }
        }
        HitZone::ToggleGlobalHotkeys => {
            if let (Some(snap), Some(tx)) = (clone_bt_snapshot(), clone_bt_tx()) {
                let _ = tx.send(BtCommand::SetGlobalHotkeys(!snap.global_hotkeys_enabled));
            }
        }
        HitZone::ToggleStartupWin => {
            let next = !is_autostart_enabled();
            let _ = set_autostart_enabled(next);
            let now_on = is_autostart_enabled();
            APP_STATE.with(|cell| {
                if let Ok(mut opt) = cell.try_borrow_mut() {
                    if let Some(app) = opt.as_mut() {
                        app.autostart_cached = now_on;
                    }
                }
            });
        }
    }
}

unsafe fn draw_box(
    hdc: HDC,
    rect: RECT,
    radius: i32,
    fill_color: COLORREF,
    border_color: Option<COLORREF>,
) {
    let brush = CreateSolidBrush(fill_color);
    let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));

    let (pen, old_pen, created_pen) = if let Some(bc) = border_color {
        let p = CreatePen(PS_SOLID, 1, bc);
        let old = SelectObject(hdc, HGDIOBJ(p.0));
        (p, old, true)
    } else {
        let null_pen = GetStockObject(NULL_PEN);
        let old = SelectObject(hdc, null_pen);
        (windows::Win32::Graphics::Gdi::HPEN::default(), old, false)
    };

    let _ = RoundRect(hdc, rect.left, rect.top, rect.right, rect.bottom, radius, radius);

    SelectObject(hdc, old_pen);
    if created_pen {
        let _ = DeleteObject(pen);
    }
    SelectObject(hdc, old_brush);
    let _ = DeleteObject(brush);
}

unsafe fn draw_hline(hdc: HDC, x1: i32, x2: i32, y: i32, color: COLORREF) {
    let pen = CreatePen(PS_SOLID, 1, color);
    let old = SelectObject(hdc, HGDIOBJ(pen.0));
    let _ = MoveToEx(hdc, x1, y, None);
    let _ = LineTo(hdc, x2, y);
    SelectObject(hdc, old);
    let _ = DeleteObject(pen);
}

unsafe fn draw_checkbox(
    hdc: HDC,
    x: i32,
    y: i32,
    size: i32,
    checked: bool,
    pal: &ThemePalette,
    dpi: u32,
) {
    let rc = RECT {
        left: x,
        top: y,
        right: x + size,
        bottom: y + size,
    };
    let r = scale_px(3, dpi).max(2);
    if checked {
        draw_box(hdc, rc, r, pal.accent, Some(pal.accent));
        let pen_w = scale_px(2, dpi).max(1);
        let pen = CreatePen(PS_SOLID, pen_w, rgb(255, 255, 255));
        let old = SelectObject(hdc, HGDIOBJ(pen.0));

        let x1 = x + (size * 24) / 100;
        let y1 = y + (size * 52) / 100;
        let x2 = x + (size * 44) / 100;
        let y2 = y + (size * 72) / 100;
        let x3 = x + (size * 78) / 100;
        let y3 = y + (size * 30) / 100;

        let _ = MoveToEx(hdc, x1, y1, None);
        let _ = LineTo(hdc, x2, y2);
        let _ = LineTo(hdc, x3, y3);

        SelectObject(hdc, old);
        let _ = DeleteObject(pen);
    } else {
        draw_box(hdc, rc, r, pal.chk_bg, Some(pal.chk_border));
    }
}

unsafe fn draw_button_frame(
    hdc: HDC,
    rc: RECT,
    hovered: bool,
    pressed: bool,
    disabled: bool,
    pal: &ThemePalette,
    dpi: u32,
) {
    let fill = if disabled {
        pal.panel_bg
    } else if pressed {
        pal.btn_pressed
    } else if hovered {
        pal.btn_hover
    } else {
        pal.btn_bg
    };
    draw_box(hdc, rc, scale_px(4, dpi), fill, Some(pal.btn_border));
}

unsafe fn draw_button(
    hdc: HDC,
    rc: RECT,
    label: &str,
    hovered: bool,
    pressed: bool,
    disabled: bool,
    pal: &ThemePalette,
    dpi: u32,
) {
    draw_button_frame(hdc, rc, hovered, pressed, disabled, pal, dpi);
    let txt_col = if disabled {
        pal.text_disabled
    } else {
        pal.text_primary
    };
    draw_text_str(hdc, label, rc, txt_col, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

#[derive(Clone, Copy)]
enum TransportGlyph {
    Previous,
    Play,
    Pause,
    Next,
    Speaker(bool),
}

/// Vẽ các ký hiệu Media & Loa bằng hình học vector phẳng GDI sắc nét (tuyệt đối không dùng emoji)
unsafe fn draw_transport_glyph(
    hdc: HDC,
    rc: RECT,
    glyph: TransportGlyph,
    color: COLORREF,
    dpi: u32,
) {
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    let s = |v: i32| scale_px(v, dpi).max(1);

    let brush = CreateSolidBrush(color);
    let pen = CreatePen(PS_SOLID, 1, color);
    let old_b = SelectObject(hdc, HGDIOBJ(brush.0));
    let old_p = SelectObject(hdc, HGDIOBJ(pen.0));

    match glyph {
        TransportGlyph::Play => {
            let pts = [
                POINT { x: cx - s(3), y: cy - s(5) },
                POINT { x: cx + s(5), y: cy },
                POINT { x: cx - s(3), y: cy + s(5) },
            ];
            let _ = Polygon(hdc, &pts);
        }
        TransportGlyph::Pause => {
            let r1 = RECT {
                left: cx - s(4),
                top: cy - s(5),
                right: cx - s(1),
                bottom: cy + s(5),
            };
            let r2 = RECT {
                left: cx + s(1),
                top: cy - s(5),
                right: cx + s(4),
                bottom: cy + s(5),
            };
            FillRect(hdc, &r1, brush);
            FillRect(hdc, &r2, brush);
        }
        TransportGlyph::Previous => {
            let bar = RECT {
                left: cx - s(5),
                top: cy - s(5),
                right: cx - s(3),
                bottom: cy + s(5),
            };
            FillRect(hdc, &bar, brush);
            let pts = [
                POINT { x: cx + s(4), y: cy - s(5) },
                POINT { x: cx - s(2), y: cy },
                POINT { x: cx + s(4), y: cy + s(5) },
            ];
            let _ = Polygon(hdc, &pts);
        }
        TransportGlyph::Next => {
            let bar = RECT {
                left: cx + s(3),
                top: cy - s(5),
                right: cx + s(5),
                bottom: cy + s(5),
            };
            FillRect(hdc, &bar, brush);
            let pts = [
                POINT { x: cx - s(4), y: cy - s(5) },
                POINT { x: cx + s(2), y: cy },
                POINT { x: cx - s(4), y: cy + s(5) },
            ];
            let _ = Polygon(hdc, &pts);
        }
        TransportGlyph::Speaker(muted) => {
            let sx = cx - s(2);
            let cone = [
                POINT { x: sx - s(4), y: cy - s(2) },
                POINT { x: sx - s(1), y: cy - s(2) },
                POINT { x: sx + s(3), y: cy - s(5) },
                POINT { x: sx + s(3), y: cy + s(5) },
                POINT { x: sx - s(1), y: cy + s(2) },
                POINT { x: sx - s(4), y: cy + s(2) },
            ];
            let _ = Polygon(hdc, &cone);

            let wave_pen = CreatePen(PS_SOLID, s(1), color);
            SelectObject(hdc, HGDIOBJ(wave_pen.0));
            if muted {
                let _ = MoveToEx(hdc, sx + s(5), cy - s(3), None);
                let _ = LineTo(hdc, sx + s(10), cy + s(3));
                let _ = MoveToEx(hdc, sx + s(10), cy - s(3), None);
                let _ = LineTo(hdc, sx + s(5), cy + s(3));
            } else {
                let _ = MoveToEx(hdc, sx + s(6), cy - s(3), None);
                let _ = LineTo(hdc, sx + s(7), cy);
                let _ = LineTo(hdc, sx + s(6), cy + s(3));

                let _ = MoveToEx(hdc, sx + s(8), cy - s(5), None);
                let _ = LineTo(hdc, sx + s(10), cy);
                let _ = LineTo(hdc, sx + s(8), cy + s(5));
            }
            SelectObject(hdc, HGDIOBJ(pen.0));
            let _ = DeleteObject(wave_pen);
        }
    }

    SelectObject(hdc, old_p);
    SelectObject(hdc, old_b);
    let _ = DeleteObject(pen);
    let _ = DeleteObject(brush);
}

unsafe fn draw_volume_slider(
    hdc: HDC,
    track_rc: RECT,
    volume: f32,
    muted: bool,
    enabled: bool,
    pal: &ThemePalette,
    dpi: u32,
) {
    let s = |v: i32| scale_px(v, dpi);
    let cy = (track_rc.top + track_rc.bottom) / 2;
    let bar_h = s(4).max(3);
    let bar_rc = RECT {
        left: track_rc.left,
        top: cy - bar_h / 2,
        right: track_rc.right,
        bottom: cy + (bar_h + 1) / 2,
    };
    draw_box(hdc, bar_rc, bar_h, pal.slider_track, None);

    let effective_vol = if muted { 0.0 } else { volume.clamp(0.0, 1.0) };
    let fill_w = ((bar_rc.right - bar_rc.left) as f32 * effective_vol).round() as i32;
    let fill_col = if enabled && !muted {
        pal.accent
    } else {
        pal.text_disabled
    };

    if fill_w > 0 {
        let fill_rc = RECT {
            left: bar_rc.left,
            top: bar_rc.top,
            right: (bar_rc.left + fill_w).min(bar_rc.right),
            bottom: bar_rc.bottom,
        };
        draw_box(hdc, fill_rc, bar_h, fill_col, None);
    }

    let thumb_r = s(6).max(4);
    let thumb_x = (bar_rc.left + fill_w).clamp(bar_rc.left + thumb_r / 2, bar_rc.right - thumb_r / 2);
    let thumb_col = if enabled && !muted {
        pal.slider_thumb
    } else {
        pal.text_disabled
    };

    let brush = CreateSolidBrush(thumb_col);
    let old_b = SelectObject(hdc, HGDIOBJ(brush.0));
    let old_p = SelectObject(hdc, GetStockObject(NULL_PEN));
    let _ = Ellipse(
        hdc,
        thumb_x - thumb_r,
        cy - thumb_r,
        thumb_x + thumb_r,
        cy + thumb_r,
    );
    SelectObject(hdc, old_p);
    SelectObject(hdc, old_b);
    let _ = DeleteObject(brush);
}

unsafe fn draw_text_str(
    hdc: HDC,
    text: &str,
    mut rect: RECT,
    color: COLORREF,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    SetTextColor(hdc, color);
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let _ = DrawTextW(hdc, &mut wide, &mut rect, flags | DT_NOPREFIX);
}

unsafe fn create_ui_font(px_height: i32, weight: i32) -> windows::Win32::Graphics::Gdi::HFONT {
    CreateFontW(
        -px_height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        DEFAULT_PITCH.0 as u32,
        w!("Segoe UI"),
    )
}

unsafe fn paint_window(hwnd: HWND, hdc_screen: HDC) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = rc.right - rc.left;
    let height = rc.bottom - rc.top;
    if width <= 0 || height <= 0 {
        return;
    }

    let dpi = GetDpiForWindow(hwnd).max(96);
    let s = |v: i32| scale_px(v, dpi);

    let (snap, hover_zone, pressed_zone, scroll_offset, autostart_on, light_theme) =
        APP_STATE.with(|cell| {
            if let Ok(opt) = cell.try_borrow() {
                if let Some(app) = opt.as_ref() {
                    let snap = app
                        .bt
                        .snapshot
                        .lock()
                        .map(|st| st.clone())
                        .unwrap_or_default();
                    return (
                        snap,
                        app.hover_zone.clone(),
                        app.pressed_zone.clone(),
                        app.scroll_offset,
                        app.autostart_cached,
                        app.light_theme,
                    );
                }
            }
            (
                BtSnapshot::default(),
                HitZone::None,
                HitZone::None,
                0,
                false,
                false,
            )
        });

    let tr = snap.language.strings();
    let pal = ThemePalette::from_system(light_theme);

    let mem_dc = CreateCompatibleDC(hdc_screen);
    let mem_bmp = CreateCompatibleBitmap(hdc_screen, width, height);
    let old_bmp = SelectObject(mem_dc, HGDIOBJ(mem_bmp.0));

    let bg_brush = CreateSolidBrush(pal.win_bg);
    FillRect(mem_dc, &rc, bg_brush);
    let _ = DeleteObject(bg_brush);
    SetBkMode(mem_dc, TRANSPARENT);

    let font_regular = create_ui_font(s(12), FW_NORMAL.0 as i32);
    let font_name = create_ui_font(s(13), FW_SEMIBOLD.0 as i32);
    let font_small = create_ui_font(s(11), FW_NORMAL.0 as i32);

    let mut hits: Vec<HitRect> = Vec::new();
    let pad = s(10);

    // 1. Thanh tiêu đề trên cùng: Nhãn trái + Nút EN v + Nút Refresh
    let top_y = s(8);
    let top_h = s(24);
    let refresh_w = match snap.language {
        Language::German => s(84),
        Language::Spanish | Language::French => s(74),
        _ => s(64),
    };
    let refresh_rc = RECT {
        left: width - pad - refresh_w,
        top: top_y,
        right: width - pad,
        bottom: top_y + top_h,
    };

    let lang_w = s(44);
    let lang_rc = RECT {
        left: refresh_rc.left - lang_w - s(5),
        top: top_y,
        right: refresh_rc.left - s(5),
        bottom: top_y + top_h,
    };

    let old_font = SelectObject(mem_dc, HGDIOBJ(font_regular.0));
    draw_text_str(
        mem_dc,
        tr.header_devices,
        RECT {
            left: pad + s(2),
            top: top_y,
            right: lang_rc.left - s(6),
            bottom: top_y + top_h,
        },
        pal.text_secondary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    let lang_label = format!("{} \u{25BE}", snap.language.code());
    draw_button(
        mem_dc,
        lang_rc,
        &lang_label,
        hover_zone == HitZone::LangBtn,
        pressed_zone == HitZone::LangBtn,
        false,
        &pal,
        dpi,
    );
    hits.push(HitRect {
        rect: lang_rc,
        zone: HitZone::LangBtn,
    });

    draw_button(
        mem_dc,
        refresh_rc,
        tr.btn_refresh,
        hover_zone == HitZone::RefreshBtn,
        pressed_zone == HitZone::RefreshBtn,
        false,
        &pal,
        dpi,
    );
    hits.push(HitRect {
        rect: refresh_rc,
        zone: HitZone::RefreshBtn,
    });

    // 2. Tính tọa độ 3 checkbox dưới đáy & Khung Media/Volume ngay phía trên
    let footer_h = s(74);
    let footer_top = height - footer_h - s(6);

    let media_h = s(64);
    let media_top = footer_top - media_h - s(8);
    let media_rc = RECT {
        left: pad,
        top: media_top,
        right: width - pad,
        bottom: media_top + media_h,
    };

    // 3. Khung danh sách thiết bị Bluetooth ở giữa
    let list_rc = RECT {
        left: pad,
        top: top_y + top_h + s(6),
        right: width - pad,
        bottom: (media_top - s(7)).max(top_y + top_h + s(50)),
    };
    draw_box(mem_dc, list_rc, s(4), pal.panel_bg, Some(pal.border));

    let row_h = s(46);
    let inner_top = list_rc.top + 1;
    let inner_bottom = list_rc.bottom - 1;
    let visible_h = (inner_bottom - inner_top).max(1);
    let total_h = snap.devices.len() as i32 * row_h;
    let max_scroll = (total_h - visible_h).max(0);
    let clamped_scroll = scroll_offset.clamp(0, max_scroll);

    let clip_saved = SaveDC(mem_dc);
    let _ = IntersectClipRect(
        mem_dc,
        list_rc.left + 1,
        inner_top,
        list_rc.right - 1,
        inner_bottom,
    );

    if snap.devices.is_empty() {
        SelectObject(mem_dc, HGDIOBJ(font_regular.0));
        let empty_msg = if snap.bt_unavailable {
            tr.empty_bt_error
        } else {
            tr.empty_no_devices
        };
        draw_text_str(
            mem_dc,
            empty_msg,
            RECT {
                left: list_rc.left + s(10),
                top: list_rc.top,
                right: list_rc.right - s(10),
                bottom: list_rc.bottom,
            },
            pal.text_secondary,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    } else {
        let chk_size = s(14);
        let action_btn_w = match snap.language {
            Language::Spanish | Language::French | Language::German => s(82),
            Language::English => s(74),
            _ => s(64),
        };
        let auto_col_w = match snap.language {
            Language::Vietnamese => s(64),
            _ => s(48),
        };

        for (idx, dev) in snap.devices.iter().enumerate() {
            let ry = inner_top + idx as i32 * row_h - clamped_scroll;
            if ry + row_h < inner_top || ry > inner_bottom {
                continue;
            }

            if idx > 0 {
                draw_hline(
                    mem_dc,
                    list_rc.left + s(10),
                    list_rc.right - s(10),
                    ry,
                    pal.divider,
                );
            }

            let btn_h = s(25);
            let btn_rc = RECT {
                left: list_rc.right - action_btn_w - s(8),
                top: ry + (row_h - btn_h) / 2,
                right: list_rc.right - s(8),
                bottom: ry + (row_h + btn_h) / 2,
            };

            let (btn_lbl, is_busy) = match dev.status {
                DeviceConnStatus::Connected => (tr.btn_disconnect, false),
                DeviceConnStatus::Connecting => ("...", true),
                _ => (tr.btn_connect, false),
            };
            SelectObject(mem_dc, HGDIOBJ(font_regular.0));
            draw_button(
                mem_dc,
                btn_rc,
                btn_lbl,
                hover_zone == HitZone::DeviceActionBtn(idx),
                pressed_zone == HitZone::DeviceActionBtn(idx),
                is_busy,
                &pal,
                dpi,
            );

            let mut hit_btn = btn_rc;
            hit_btn.top = hit_btn.top.max(inner_top);
            hit_btn.bottom = hit_btn.bottom.min(inner_bottom);
            if hit_btn.bottom > hit_btn.top {
                hits.push(HitRect {
                    rect: hit_btn,
                    zone: HitZone::DeviceActionBtn(idx),
                });
            }

            let auto_rc = RECT {
                left: btn_rc.left - auto_col_w - s(6),
                top: ry + s(8),
                right: btn_rc.left - s(4),
                bottom: ry + row_h - s(8),
            };
            let chk_y = ry + (row_h - chk_size) / 2;
            draw_checkbox(
                mem_dc,
                auto_rc.left,
                chk_y,
                chk_size,
                dev.auto_remembered,
                &pal,
                dpi,
            );
            SelectObject(mem_dc, HGDIOBJ(font_small.0));
            draw_text_str(
                mem_dc,
                tr.chk_auto_short,
                RECT {
                    left: auto_rc.left + chk_size + s(5),
                    top: ry,
                    right: auto_rc.right,
                    bottom: ry + row_h,
                },
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            let mut hit_auto = auto_rc;
            hit_auto.top = hit_auto.top.max(inner_top);
            hit_auto.bottom = hit_auto.bottom.min(inner_bottom);
            if hit_auto.bottom > hit_auto.top {
                hits.push(HitRect {
                    rect: hit_auto,
                    zone: HitZone::DeviceAutoChk(idx),
                });
            }

            SelectObject(mem_dc, HGDIOBJ(font_name.0));
            draw_text_str(
                mem_dc,
                &dev.name,
                RECT {
                    left: list_rc.left + s(10),
                    top: ry + s(5),
                    right: auto_rc.left - s(6),
                    bottom: ry + s(24),
                },
                pal.text_primary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            let (st_text, st_col) = match dev.status {
                DeviceConnStatus::Connected => (tr.status_connected, pal.text_connected),
                DeviceConnStatus::Connecting => (tr.status_connecting, pal.text_secondary),
                DeviceConnStatus::WaitingAuto => (tr.status_waiting_auto, pal.text_secondary),
                DeviceConnStatus::PausedByUser => (tr.status_paused, pal.text_secondary),
                DeviceConnStatus::Disconnected => (tr.status_disconnected, pal.text_secondary),
            };
            SelectObject(mem_dc, HGDIOBJ(font_small.0));
            draw_text_str(
                mem_dc,
                st_text,
                RECT {
                    left: list_rc.left + s(10),
                    top: ry + s(24),
                    right: auto_rc.left - s(6),
                    bottom: ry + row_h - s(4),
                },
                st_col,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }

    let _ = RestoreDC(mem_dc, clip_saved);

    // 4. KHUNG ĐIỀU KHIỂN NHẠC AVRCP & THANH TRƯỢT ÂM LƯỢNG ĐIỆN THOẠI RIÊNG
    draw_box(mem_dc, media_rc, s(4), pal.panel_bg, Some(pal.border));
    let media_active = snap.any_connected;

    // Hàng trên: Tên bài hát / Nghệ sĩ + 3 nút [|<] [>/||] [>|]
    let tbtn_w = s(27);
    let tbtn_h = s(22);
    let tbtn_y = media_rc.top + s(6);
    let next_rc = RECT {
        left: media_rc.right - s(8) - tbtn_w,
        top: tbtn_y,
        right: media_rc.right - s(8),
        bottom: tbtn_y + tbtn_h,
    };
    let pp_rc = RECT {
        left: next_rc.left - s(4) - tbtn_w,
        top: tbtn_y,
        right: next_rc.left - s(4),
        bottom: tbtn_y + tbtn_h,
    };
    let prev_rc = RECT {
        left: pp_rc.left - s(4) - tbtn_w,
        top: tbtn_y,
        right: pp_rc.left - s(4),
        bottom: tbtn_y + tbtn_h,
    };

    let glyph_col = if media_active {
        pal.text_primary
    } else {
        pal.text_disabled
    };

    draw_button_frame(
        mem_dc,
        prev_rc,
        hover_zone == HitZone::MediaPrevBtn,
        pressed_zone == HitZone::MediaPrevBtn,
        !media_active,
        &pal,
        dpi,
    );
    draw_transport_glyph(mem_dc, prev_rc, TransportGlyph::Previous, glyph_col, dpi);

    draw_button_frame(
        mem_dc,
        pp_rc,
        hover_zone == HitZone::MediaPlayPauseBtn,
        pressed_zone == HitZone::MediaPlayPauseBtn,
        !media_active,
        &pal,
        dpi,
    );
    let pp_glyph = if snap.media.is_playing {
        TransportGlyph::Pause
    } else {
        TransportGlyph::Play
    };
    draw_transport_glyph(mem_dc, pp_rc, pp_glyph, glyph_col, dpi);

    draw_button_frame(
        mem_dc,
        next_rc,
        hover_zone == HitZone::MediaNextBtn,
        pressed_zone == HitZone::MediaNextBtn,
        !media_active,
        &pal,
        dpi,
    );
    draw_transport_glyph(mem_dc, next_rc, TransportGlyph::Next, glyph_col, dpi);

    if media_active {
        hits.push(HitRect {
            rect: prev_rc,
            zone: HitZone::MediaPrevBtn,
        });
        hits.push(HitRect {
            rect: pp_rc,
            zone: HitZone::MediaPlayPauseBtn,
        });
        hits.push(HitRect {
            rect: next_rc,
            zone: HitZone::MediaNextBtn,
        });
    }

    let track_title = if !media_active {
        tr.media_idle.to_string()
    } else if !snap.media.title.is_empty() && !snap.media.artist.is_empty() {
        format!("{} - {}", snap.media.title, snap.media.artist)
    } else if !snap.media.title.is_empty() {
        snap.media.title.clone()
    } else {
        tr.media_ready.to_string()
    };

    SelectObject(mem_dc, HGDIOBJ(font_regular.0));
    draw_text_str(
        mem_dc,
        &track_title,
        RECT {
            left: media_rc.left + s(10),
            top: tbtn_y,
            right: prev_rc.left - s(8),
            bottom: tbtn_y + tbtn_h,
        },
        if media_active && !snap.media.title.is_empty() {
            pal.text_primary
        } else {
            pal.text_secondary
        },
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Hàng dưới: Nút Loa Mute + Thanh trượt âm lượng riêng 0-100% + Số %
    let vrow_y = media_rc.top + s(34);
    let vrow_h = s(22);
    let mute_rc = RECT {
        left: media_rc.left + s(8),
        top: vrow_y,
        right: media_rc.left + s(35),
        bottom: vrow_y + vrow_h,
    };

    draw_button_frame(
        mem_dc,
        mute_rc,
        hover_zone == HitZone::MuteBtn,
        pressed_zone == HitZone::MuteBtn,
        !media_active,
        &pal,
        dpi,
    );
    draw_transport_glyph(
        mem_dc,
        mute_rc,
        TransportGlyph::Speaker(snap.audio.user_muted),
        glyph_col,
        dpi,
    );
    hits.push(HitRect {
        rect: mute_rc,
        zone: HitZone::MuteBtn,
    });

    let pct_w = s(42);
    let pct_rc = RECT {
        left: media_rc.right - s(8) - pct_w,
        top: vrow_y,
        right: media_rc.right - s(8),
        bottom: vrow_y + vrow_h,
    };

    let slider_rc = RECT {
        left: mute_rc.right + s(10),
        top: vrow_y,
        right: pct_rc.left - s(6),
        bottom: vrow_y + vrow_h,
    };

    draw_volume_slider(
        mem_dc,
        slider_rc,
        snap.audio.volume,
        snap.audio.user_muted,
        media_active,
        &pal,
        dpi,
    );
    hits.push(HitRect {
        rect: slider_rc,
        zone: HitZone::VolumeSlider,
    });

    SelectObject(mem_dc, HGDIOBJ(font_small.0));
    let vol_txt = if snap.audio.user_muted {
        tr.volume_muted.to_string()
    } else {
        format!("{}%", (snap.audio.volume * 100.0).round() as i32)
    };
    draw_text_str(
        mem_dc,
        &vol_txt,
        pct_rc,
        pal.text_secondary,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );

    // 5. Ba dòng tùy chọn checkbox ở cuối cửa sổ
    let chk_sz = s(15);
    SelectObject(mem_dc, HGDIOBJ(font_regular.0));

    let opt1_rc = RECT {
        left: pad + s(2),
        top: footer_top,
        right: width - pad,
        bottom: footer_top + s(23),
    };
    draw_checkbox(
        mem_dc,
        opt1_rc.left,
        opt1_rc.top + (s(23) - chk_sz) / 2,
        chk_sz,
        snap.auto_reconnect_enabled,
        &pal,
        dpi,
    );
    draw_text_str(
        mem_dc,
        tr.opt_auto_reconnect,
        RECT {
            left: opt1_rc.left + chk_sz + s(7),
            top: opt1_rc.top,
            right: opt1_rc.right,
            bottom: opt1_rc.bottom,
        },
        pal.text_primary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    hits.push(HitRect {
        rect: opt1_rc,
        zone: HitZone::ToggleGlobalAuto,
    });

    let opt2_rc = RECT {
        left: pad + s(2),
        top: footer_top + s(25),
        right: width - pad,
        bottom: footer_top + s(48),
    };
    draw_checkbox(
        mem_dc,
        opt2_rc.left,
        opt2_rc.top + (s(23) - chk_sz) / 2,
        chk_sz,
        snap.global_hotkeys_enabled,
        &pal,
        dpi,
    );
    draw_text_str(
        mem_dc,
        tr.opt_global_hotkeys,
        RECT {
            left: opt2_rc.left + chk_sz + s(7),
            top: opt2_rc.top,
            right: opt2_rc.right,
            bottom: opt2_rc.bottom,
        },
        pal.text_primary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    hits.push(HitRect {
        rect: opt2_rc,
        zone: HitZone::ToggleGlobalHotkeys,
    });

    let opt3_rc = RECT {
        left: pad + s(2),
        top: footer_top + s(50),
        right: width - pad,
        bottom: footer_top + s(73),
    };
    draw_checkbox(
        mem_dc,
        opt3_rc.left,
        opt3_rc.top + (s(23) - chk_sz) / 2,
        chk_sz,
        autostart_on,
        &pal,
        dpi,
    );
    draw_text_str(
        mem_dc,
        tr.opt_start_with_windows,
        RECT {
            left: opt3_rc.left + chk_sz + s(7),
            top: opt3_rc.top,
            right: opt3_rc.right,
            bottom: opt3_rc.bottom,
        },
        pal.text_primary,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    hits.push(HitRect {
        rect: opt3_rc,
        zone: HitZone::ToggleStartupWin,
    });

    let _ = BitBlt(hdc_screen, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);

    SelectObject(mem_dc, old_font);
    let _ = DeleteObject(font_regular);
    let _ = DeleteObject(font_name);
    let _ = DeleteObject(font_small);

    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(mem_bmp);
    let _ = DeleteDC(mem_dc);

    APP_STATE.with(|cell| {
        if let Ok(mut opt) = cell.try_borrow_mut() {
            if let Some(app) = opt.as_mut() {
                app.hit_rects = hits;
                app.lang_btn_rect = lang_rc;
                app.media_panel_rect = media_rc;
                app.slider_track_rect = slider_rc;
                app.max_scroll = max_scroll;
                app.scroll_offset = clamped_scroll;
            }
        }
    });
}
