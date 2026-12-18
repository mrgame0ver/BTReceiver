use crate::bluetooth::extract_bt_mac_hex;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaMetadata {
    pub has_session: bool,
    pub is_playing: bool,
    pub title: String,
    pub artist: String,
}

const KNOWN_LOCAL_PC_APPS: &[&str] = &[
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "vivaldi",
    "opera",
    "spotify",
    "vlc",
    "mpv",
    "mpc-hc",
    "mpc-be",
    "potplayer",
    "foobar2000",
    "aimp",
    "itunes",
    "applemusic",
    "zunemusic",
    "wmplayer",
    "soundrecorder",
    "discord",
    "telegram",
    "teams",
    "zoom",
];

fn score_session_for_phone(
    source_id: &str,
    connected_devices: &[(String, String)],
) -> Option<u8> {
    let lower = source_id.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }

    // Khớp chính xác theo địa chỉ Bluetooth MAC 12 ký tự hex hoặc tên điện thoại đang kết nối
    for (dev_id, dev_name) in connected_devices {
        if let Some(mac) = extract_bt_mac_hex(dev_id) {
            let mac_low = mac.to_ascii_lowercase();
            // Kiểm tra cả dạng liền `e441d46bf250` và dạng có dấu hai chấm `e4:41:d4:6b:f2:50`
            let mac_colon = format!(
                "{}:{}:{}:{}:{}:{}",
                &mac_low[0..2],
                &mac_low[2..4],
                &mac_low[4..6],
                &mac_low[6..8],
                &mac_low[8..10],
                &mac_low[10..12]
            );
            if lower.contains(&mac_low) || lower.contains(&mac_colon) {
                return Some(100);
            }
        }
        let name_low = dev_name.trim().to_ascii_lowercase();
        if name_low.len() >= 3 && lower.contains(&name_low) {
            return Some(95);
        }
    }

    // Khớp theo tiền tố driver Bluetooth AVRCP/A2DP của Windows
    if lower.contains("bthenum")
        || lower.contains("bluetooth")
        || lower.contains("btha2dp")
        || lower.contains("avrcp")
        || lower.contains("a2dp")
    {
        return Some(90);
    }

    // Loại trừ tuyệt đối các ứng dụng phát nhạc nội bộ trên máy tính (.exe / trình duyệt / app PC)
    if lower.ends_with(".exe") {
        return None;
    }
    for app in KNOWN_LOCAL_PC_APPS {
        if lower.contains(app) {
            return None;
        }
    }

    // Các session hệ thống không phải .exe còn lại khi điện thoại đang kết nối
    Some(50)
}

fn find_phone_media_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    connected_devices: &[(String, String)],
) -> Option<GlobalSystemMediaTransportControlsSession> {
    if connected_devices.is_empty() {
        return None;
    }
    let sessions = manager.GetSessions().ok()?;
    let count = sessions.Size().ok()?;

    let mut best: Option<(u8, GlobalSystemMediaTransportControlsSession)> = None;
    for i in 0..count {
        let Ok(session) = sessions.GetAt(i) else {
            continue;
        };
        let Ok(src) = session.SourceAppUserModelId() else {
            continue;
        };
        let src_str = src.to_string_lossy();
        if let Some(score) = score_session_for_phone(&src_str, connected_devices) {
            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                best = Some((score, session));
            }
        }
    }
    best.map(|(_, s)| s)
}

pub struct AvrcpMediaController {
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
}

impl AvrcpMediaController {
    pub fn new() -> Self {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok());
        Self { manager }
    }

    fn ensure_manager(&mut self) -> Option<&GlobalSystemMediaTransportControlsSessionManager> {
        if self.manager.is_none() {
            self.manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()
                .and_then(|op| op.get().ok());
        }
        self.manager.as_ref()
    }

    pub fn query_metadata(&mut self, connected_devices: &[(String, String)]) -> MediaMetadata {
        if connected_devices.is_empty() {
            return MediaMetadata::default();
        }
        let Some(mgr) = self.ensure_manager() else {
            return MediaMetadata::default();
        };
        let Some(session) = find_phone_media_session(mgr, connected_devices) else {
            return MediaMetadata::default();
        };

        let is_playing = session
            .GetPlaybackInfo()
            .ok()
            .and_then(|info| info.PlaybackStatus().ok())
            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);

        let (title, artist) = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok())
            .map(|props| {
                let t = props
                    .Title()
                    .map(|s| s.to_string_lossy().trim().to_string())
                    .unwrap_or_default();
                let a = props
                    .Artist()
                    .map(|s| s.to_string_lossy().trim().to_string())
                    .unwrap_or_default();
                (t, a)
            })
            .unwrap_or_default();

        MediaMetadata {
            has_session: true,
            is_playing,
            title,
            artist,
        }
    }

    pub fn execute_action(&mut self, connected_devices: &[(String, String)], action: MediaAction) -> bool {
        let Some(mgr) = self.ensure_manager() else {
            return false;
        };
        let Some(session) = find_phone_media_session(mgr, connected_devices) else {
            return false;
        };

        let op_res = match action {
            MediaAction::PlayPause => {
                let is_playing = session
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|info| info.PlaybackStatus().ok())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);

                if is_playing {
                    session
                        .TryPauseAsync()
                        .or_else(|_| session.TryTogglePlayPauseAsync())
                } else {
                    session
                        .TryPlayAsync()
                        .or_else(|_| session.TryTogglePlayPauseAsync())
                }
            }
            MediaAction::Next => session.TrySkipNextAsync(),
            MediaAction::Previous => session.TrySkipPreviousAsync(),
        };

        op_res
            .ok()
            .and_then(|op| op.get().ok())
            .unwrap_or(false)
    }
}
