use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};

const RUN_REG_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_REG_VALUE_NAME: PCWSTR = w!("BTReceiver");
const LEGACY_REG_VALUE_NAME: PCWSTR = w!("BtAudioReceiverRust");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub language: Language,
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,
    #[serde(default)]
    pub remembered_devices: HashSet<String>,
    #[serde(default)]
    pub last_connected_id: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::English,
            auto_reconnect: true,
            remembered_devices: HashSet::new(),
            last_connected_id: None,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let base = PathBuf::from(&appdata);
            let dir = base.join("BTReceiver");
            let _ = fs::create_dir_all(&dir);
            let cfg_file = dir.join("config.json");

            // Tự động kế thừa danh sách điện thoại đã nhớ từ bản cũ nếu có
            if !cfg_file.exists() {
                let legacy = base.join("BtAudioReceiverRust").join("config.json");
                if legacy.exists() {
                    let _ = fs::copy(&legacy, &cfg_file);
                }
            }
            return cfg_file;
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                return parent.join("btreceiver_config.json");
            }
        }
        PathBuf::from("btreceiver_config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn remember_device(&mut self, id: &str) {
        self.remembered_devices.insert(id.to_string());
        self.last_connected_id = Some(id.to_string());
        self.save();
    }

    pub fn toggle_remember_device(&mut self, id: &str) -> bool {
        let enabled = if self.remembered_devices.contains(id) {
            self.remembered_devices.remove(id);
            false
        } else {
            self.remembered_devices.insert(id.to_string());
            if self.last_connected_id.is_none() {
                self.last_connected_id = Some(id.to_string());
            }
            true
        };
        self.save();
        enabled
    }
}

pub fn is_system_light_theme() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let mut val: u32 = 0;
        let mut len: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut len),
        );
        let _ = RegCloseKey(hkey);
        status == ERROR_SUCCESS && val != 0
    }
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_REG_SUBKEY, 0, KEY_READ, &mut hkey) != ERROR_SUCCESS
        {
            return false;
        }
        let mut data_len: u32 = 0;
        let status = RegQueryValueExW(
            hkey,
            RUN_REG_VALUE_NAME,
            None,
            None,
            None,
            Some(&mut data_len),
        );
        let _ = RegCloseKey(hkey);
        status == ERROR_SUCCESS && data_len > 2
    }
}

/// Nếu người dùng đã bật Start with Windows rồi di chuyển file `BTReceiver.exe` sang thư mục khác
/// (rất phổ biến khi tải file portable từ GitHub về máy khác), tự cập nhật lại đường dẫn chuẩn.
pub fn sync_autostart_path_if_enabled() {
    if is_autostart_enabled() {
        let _ = set_autostart_enabled(true);
    }
}

pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_REG_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if status != ERROR_SUCCESS {
            return Err(format!("Registry open failed: {:?}", status));
        }

        // Dọn khóa tên cũ nếu còn tồn tại
        let _ = RegDeleteValueW(hkey, LEGACY_REG_VALUE_NAME);

        let res = if enable {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --tray", exe.display());
            let mut wide: Vec<u16> = cmd.encode_utf16().collect();
            wide.push(0);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let st = RegSetValueExW(hkey, RUN_REG_VALUE_NAME, 0, REG_SZ, Some(bytes));
            if st == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("Registry write failed: {:?}", st))
            }
        } else {
            let _ = RegDeleteValueW(hkey, RUN_REG_VALUE_NAME);
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        res
    }
}
