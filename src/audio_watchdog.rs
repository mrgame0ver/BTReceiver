use crate::bluetooth::{BtCommand, extract_bt_mac_hex};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionManager2, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart,
    ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::Media::KernelStreaming::{IKsJackDescription, KSJACK_DESCRIPTION};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};

const SESSION_ENDPOINT_MARKER: &str = "%b{";
const CAPTURE_ENDPOINT_PREFIX: &str = "{0.0.1.00000000}.";
const NULL_GUID: &str = "{00000000-0000-0000-0000-000000000000}";
const GUID_LEN: usize = 38;

const SILENCE_PEAK: f32 = 0.00001;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(1000);
const SESSION_SETTLE: Duration = Duration::from_millis(1000);
/// KS capture pin chuyển sang trạng thái PAUSE sau ~721ms kể từ khi loopback session bị Mute.
/// Giữ Mute 1000ms rồi Unmute sẽ ép Windows Audiosrv khởi động lại luồng capture sang RUN ngay lập tức.
const MUTE_HOLD: Duration = Duration::from_millis(1000);
const UNMUTE_SETTLE: Duration = Duration::from_millis(1400);
const SILENT_SAMPLES_BEFORE_KICK: usize = 2;
const MAX_SILENCE_KICKS: usize = 3;

pub enum WatchdogCmd {
    /// Cập nhật tập các Device ID hiện đang ở trạng thái Connected
    SetActiveDevices(HashSet<String>),
    /// Yêu cầu chủ động làm mới luồng âm thanh cho các thiết bị đang kết nối
    ManualKickAll,
    /// Dừng luồng watchdog và đảm bảo mở lại toàn bộ Mute (nếu đang giữ) trước khi thoát
    Shutdown,
}

pub struct AudioWatchdogHandle {
    pub tx: Sender<WatchdogCmd>,
    join_handle: Option<JoinHandle<()>>,
}

impl AudioWatchdogHandle {
    pub fn spawn(bt_tx: Sender<BtCommand>) -> Self {
        let (tx, rx) = mpsc::channel::<WatchdogCmd>();
        let handle = thread::Builder::new()
            .name("btreceiver-audio-watchdog".to_string())
            .spawn(move || {
                run_watchdog_thread(rx, bt_tx);
            })
            .expect("Failed to spawn audio stream watchdog thread");

        Self {
            tx,
            join_handle: Some(handle),
        }
    }

    pub fn reconcile(&self, active_ids: HashSet<String>) {
        let _ = self.tx.send(WatchdogCmd::SetActiveDevices(active_ids));
    }

    pub fn manual_kick(&self) {
        let _ = self.tx.send(WatchdogCmd::ManualKickAll);
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(WatchdogCmd::Shutdown);
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.join();
        }
    }
}

#[derive(Clone)]
struct EndpointBinding {
    capture_endpoint_id: String,
    endpoint_guid: String,
    render_endpoint_id: String,
}

#[derive(Default)]
struct AudioSample {
    endpoint_found: bool,
    session_found: bool,
    session_muted: bool,
    is_streaming: Option<bool>,
    peak: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KickPhase {
    Observing,
    KickMuted,
    KickSettling,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KickReason {
    None,
    Connected,
    Silence,
    Manual,
}

struct DeviceWatchEntry {
    device_id: String,
    phase: KickPhase,
    last_reason: KickReason,
    phase_since: Instant,
    next_silence_kick_allowed_at: Option<Instant>,
    session_seen_at: Option<Instant>,
    silent_samples: usize,
    silence_kicks: usize,
    connect_kick_pending: bool,
    was_streaming: bool,
    heard_audio_this_episode: bool,
    hard_rebuild_sent_this_episode: bool,
    owns_mute: bool,
}

impl DeviceWatchEntry {
    fn new(device_id: String, now: Instant) -> Self {
        Self {
            device_id,
            phase: KickPhase::Observing,
            last_reason: KickReason::None,
            phase_since: now,
            next_silence_kick_allowed_at: None,
            session_seen_at: None,
            silent_samples: 0,
            silence_kicks: 0,
            // Khi mới kết nối (hoặc mở lại app khi điện thoại đã kết nối sẵn), chủ động đánh thức KS capture pin 1 lần nếu đang im lặng
            connect_kick_pending: true,
            was_streaming: false,
            heard_audio_this_episode: false,
            hard_rebuild_sent_this_episode: false,
            owns_mute: false,
        }
    }
}

unsafe fn pwstr_to_string_and_free(pwstr: PWSTR) -> Option<String> {
    if pwstr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while *pwstr.0.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(pwstr.0, len);
    let s = String::from_utf16_lossy(slice);
    CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
    Some(s)
}

fn to_wide_null(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// Trích xuất `{guid}` nằm sau `%b` cuối cùng trong Session Identifier của Windows Audiosrv loopback session.
fn extract_loopback_guid(session_identifier: &str) -> Option<&str> {
    let idx = session_identifier.rfind(SESSION_ENDPOINT_MARKER)?;
    // "%b{" dài 3 ký tự, giữ lại từ dấu '{'
    let guid = &session_identifier[(idx + 2)..];
    if guid.len() != GUID_LEN || !guid.ends_with('}') || guid.eq_ignore_ascii_case(NULL_GUID) {
        return None;
    }
    Some(guid)
}

unsafe fn device_id_of(device: &IMMDevice) -> Option<String> {
    let raw = device.GetId().ok()?;
    pwstr_to_string_and_free(raw)
}

/// Kiểm tra xem KS Capture Endpoint ẩn có đúng là nguồn của thiết bị Bluetooth `device_id` không.
unsafe fn is_capture_endpoint_for_device(capture: &IMMDevice, device_id: &str) -> bool {
    let Ok(topology) = capture.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else {
        return false;
    };
    let Ok(connector) = topology.GetConnector(0) else {
        return false;
    };
    let Ok(raw_connected_to) = connector.GetDeviceIdConnectedTo() else {
        return false;
    };
    let Some(connected_to) = pwstr_to_string_and_free(raw_connected_to) else {
        return false;
    };

    let ct_lower = connected_to.to_ascii_lowercase();
    let id_lower = device_id.to_ascii_lowercase();
    let id_trimmed = id_lower.trim_start_matches(r"\\?\");

    if ct_lower.ends_with(&id_lower) || ct_lower.contains(id_trimmed) {
        return true;
    }

    // Dự phòng cho các driver Bluetooth khác định dạng đường dẫn KS: khớp theo địa chỉ MAC 12 ký tự hex
    if let Some(mac_hex) = extract_bt_mac_hex(device_id) {
        if ct_lower.contains(&mac_hex.to_ascii_lowercase()) {
            return true;
        }
    }

    false
}

/// Đọc trạng thái KS Bridge Pin Jack: `Some(true)` khi điện thoại đang thực sự phát nhạc/video,
/// `Some(false)` khi điện thoại đang tạm dừng (Pause).
unsafe fn read_jack_streaming(capture: &IMMDevice) -> Option<bool> {
    let topology = capture.Activate::<IDeviceTopology>(CLSCTX_ALL, None).ok()?;
    let connector = topology.GetConnector(0).ok()?;
    let adapter_conn = connector.GetConnectedTo().ok()?;
    let part: IPart = adapter_conn.cast().ok()?;

    let mut raw_jack: *mut core::ffi::c_void = std::ptr::null_mut();
    part.Activate(CLSCTX_ALL.0, &IKsJackDescription::IID, Some(&mut raw_jack))
        .ok()?;
    if raw_jack.is_null() {
        return None;
    }
    let jack = IKsJackDescription::from_raw(raw_jack);
    let count = jack.GetJackCount().ok()?;
    if count == 0 {
        return None;
    }
    let mut desc = KSJACK_DESCRIPTION::default();
    jack.GetJackDescription(0, &mut desc).ok()?;
    Some(desc.IsConnected.as_bool())
}

struct AudioPlatform {
    bindings: HashMap<String, EndpointBinding>,
}

impl AudioPlatform {
    fn new() -> Self {
        Self {
            bindings: HashMap::new(),
        }
    }

    unsafe fn create_enumerator() -> Option<IMMDeviceEnumerator> {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
    }

    unsafe fn find_session_on_render(
        render: &IMMDevice,
        endpoint_guid: &str,
    ) -> Option<(IAudioSessionControl, String)> {
        let manager = render
            .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
            .ok()?;
        let sessions = manager.GetSessionEnumerator().ok()?;
        let count = sessions.GetCount().ok()?;

        for i in 0..count {
            let Ok(control) = sessions.GetSession(i) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(raw_ident) = control2.GetSessionIdentifier() else {
                continue;
            };
            let Some(ident) = pwstr_to_string_and_free(raw_ident) else {
                continue;
            };
            if let Some(guid) = extract_loopback_guid(&ident) {
                if guid.eq_ignore_ascii_case(endpoint_guid) {
                    let render_id = device_id_of(render).unwrap_or_default();
                    return Some((control, render_id));
                }
            }
        }
        None
    }

    unsafe fn find_session(
        enumerator: &IMMDeviceEnumerator,
        binding: &EndpointBinding,
    ) -> Option<(IAudioSessionControl, String)> {
        if !binding.render_endpoint_id.is_empty() {
            let w_id = to_wide_null(&binding.render_endpoint_id);
            if let Ok(render) = enumerator.GetDevice(PCWSTR(w_id.as_ptr())) {
                if let Some(found) = Self::find_session_on_render(&render, &binding.endpoint_guid) {
                    return Some(found);
                }
            }
        }

        let Ok(endpoints) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return None;
        };
        let count = endpoints.GetCount().unwrap_or(0);
        for i in 0..count {
            if let Ok(render) = endpoints.Item(i) {
                if let Some(found) = Self::find_session_on_render(&render, &binding.endpoint_guid) {
                    return Some(found);
                }
            }
        }
        None
    }

    unsafe fn discover_binding(
        enumerator: &IMMDeviceEnumerator,
        device_id: &str,
    ) -> Option<(EndpointBinding, IAudioSessionControl)> {
        let endpoints = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .ok()?;
        let r_count = endpoints.GetCount().ok()?;

        for r_idx in 0..r_count {
            let Ok(render) = endpoints.Item(r_idx) else {
                continue;
            };
            let Ok(manager) = render.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            let s_count = sessions.GetCount().unwrap_or(0);

            for s_idx in 0..s_count {
                let Ok(control) = sessions.GetSession(s_idx) else {
                    continue;
                };
                let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(raw_ident) = control2.GetSessionIdentifier() else {
                    continue;
                };
                let Some(ident) = pwstr_to_string_and_free(raw_ident) else {
                    continue;
                };
                let Some(guid) = extract_loopback_guid(&ident) else {
                    continue;
                };

                let capture_id = format!("{}{}", CAPTURE_ENDPOINT_PREFIX, guid);
                let w_cap = to_wide_null(&capture_id);
                let Ok(capture) = enumerator.GetDevice(PCWSTR(w_cap.as_ptr())) else {
                    continue;
                };

                if is_capture_endpoint_for_device(&capture, device_id) {
                    let binding = EndpointBinding {
                        capture_endpoint_id: capture_id,
                        endpoint_guid: guid.to_string(),
                        render_endpoint_id: device_id_of(&render).unwrap_or_default(),
                    };
                    return Some((binding, control));
                }
            }
        }
        None
    }

    fn observe(&mut self, device_id: &str) -> AudioSample {
        let mut sample = AudioSample::default();
        unsafe {
            let Some(enumerator) = Self::create_enumerator() else {
                return sample;
            };

            let mut cached_session: Option<IAudioSessionControl> = None;

            if !self.bindings.contains_key(device_id) {
                if let Some((b, ctrl)) = Self::discover_binding(&enumerator, device_id) {
                    self.bindings.insert(device_id.to_string(), b);
                    cached_session = Some(ctrl);
                } else {
                    return sample;
                }
            }

            let Some(binding) = self.bindings.get(device_id).cloned() else {
                return sample;
            };

            let w_cap = to_wide_null(&binding.capture_endpoint_id);
            let Ok(capture) = enumerator.GetDevice(PCWSTR(w_cap.as_ptr())) else {
                self.bindings.remove(device_id);
                return sample;
            };

            if capture.GetState().ok() != Some(DEVICE_STATE_ACTIVE) {
                self.bindings.remove(device_id);
                return sample;
            }

            sample.endpoint_found = true;
            sample.is_streaming = read_jack_streaming(&capture);

            if let Ok(meter) = capture.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) {
                if let Ok(p) = meter.GetPeakValue() {
                    sample.peak = p;
                }
            }

            let session_ctrl = if let Some(ctrl) = cached_session {
                Some((ctrl, binding.render_endpoint_id.clone()))
            } else {
                Self::find_session(&enumerator, &binding)
            };

            if let Some((ctrl, render_id)) = session_ctrl {
                if let Some(b_mut) = self.bindings.get_mut(device_id) {
                    b_mut.render_endpoint_id = render_id;
                }
                if sample.is_streaming.is_none() {
                    if let Ok(st) = ctrl.GetState() {
                        sample.is_streaming = Some(st == AudioSessionStateActive);
                    }
                }
                if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                    if let Ok(muted) = vol.GetMute() {
                        sample.session_found = true;
                        sample.session_muted = muted.as_bool();
                    }
                }
            }
        }
        sample
    }

    fn set_session_mute(&self, device_id: &str, muted: bool) -> bool {
        unsafe {
            let Some(binding) = self.bindings.get(device_id) else {
                return false;
            };
            let Some(enumerator) = Self::create_enumerator() else {
                return false;
            };
            let Some((ctrl, _)) = Self::find_session(&enumerator, binding) else {
                return false;
            };
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                return false;
            };
            vol.SetMute(BOOL::from(muted), std::ptr::null()).is_ok()
        }
    }
}

fn release_entry_mute(entry: &mut DeviceWatchEntry, platform: &AudioPlatform) {
    if entry.owns_mute {
        entry.owns_mute = false;
        let _ = platform.set_session_mute(&entry.device_id, false);
    }
}

fn begin_kick(
    entry: &mut DeviceWatchEntry,
    platform: &AudioPlatform,
    now: Instant,
    reason: KickReason,
) -> Duration {
    entry.owns_mute = true;
    if platform.set_session_mute(&entry.device_id, true) {
        entry.phase = KickPhase::KickMuted;
        entry.phase_since = now;
        entry.last_reason = reason;
        entry.silent_samples = 0;
        entry.connect_kick_pending = false;
        if reason == KickReason::Silence {
            entry.silence_kicks += 1;
        } else if reason == KickReason::Manual {
            entry.silence_kicks = 0;
            entry.next_silence_kick_allowed_at = None;
        }
        MUTE_HOLD
    } else {
        entry.owns_mute = false;
        entry.phase = KickPhase::Observing;
        SAMPLE_INTERVAL
    }
}

fn step_entry(
    entry: &mut DeviceWatchEntry,
    platform: &mut AudioPlatform,
    bt_tx: &Sender<BtCommand>,
    now: Instant,
    manual_request: bool,
) -> Duration {
    let sample = platform.observe(&entry.device_id);

    match entry.phase {
        KickPhase::KickMuted => {
            let elapsed = now.saturating_duration_since(entry.phase_since);
            if elapsed < MUTE_HOLD && sample.endpoint_found && sample.session_found {
                return MUTE_HOLD - elapsed;
            }
            release_entry_mute(entry, platform);
            entry.phase = KickPhase::KickSettling;
            entry.phase_since = now;
            return UNMUTE_SETTLE;
        }
        KickPhase::KickSettling => {
            let elapsed = now.saturating_duration_since(entry.phase_since);
            if elapsed < UNMUTE_SETTLE {
                return UNMUTE_SETTLE - elapsed;
            }
            entry.phase = KickPhase::Observing;
            entry.phase_since = now;
            entry.silent_samples = 0;
            if entry.last_reason == KickReason::Silence {
                let gap = if entry.silence_kicks <= 1 {
                    Duration::from_secs(2)
                } else {
                    Duration::from_secs(6)
                };
                entry.next_silence_kick_allowed_at = Some(now + gap);
            }
        }
        KickPhase::Observing => {}
    }

    if !sample.endpoint_found || !sample.session_found {
        entry.session_seen_at = None;
        entry.silent_samples = 0;
        entry.was_streaming = false;
        return SAMPLE_INTERVAL;
    }

    let seen_at = *entry.session_seen_at.get_or_insert(now);

    // Nếu driver không báo cáo Jack state (None), coi như có thể đang phát trong giai đoạn đầu mới kết nối
    let is_streaming = sample.is_streaming.unwrap_or(false);
    if is_streaming && !entry.was_streaming {
        // Điện thoại vừa bắt đầu phát một video/bài hát mới
        entry.heard_audio_this_episode = false;
        entry.hard_rebuild_sent_this_episode = false;
        entry.silence_kicks = 0;
        entry.silent_samples = 0;
        entry.next_silence_kick_allowed_at = None;
    }
    entry.was_streaming = is_streaming;

    // Nếu chính người dùng tự Mute trong Volume Mixer của Windows thì tuyệt đối tôn trọng, không tự Unmute
    if sample.session_muted {
        entry.silent_samples = 0;
        entry.connect_kick_pending = false;
        return SAMPLE_INTERVAL;
    }

    // Đã có sóng âm thực tế phát qua endpoint!
    if sample.peak > SILENCE_PEAK {
        entry.silent_samples = 0;
        entry.silence_kicks = 0;
        entry.next_silence_kick_allowed_at = None;
        entry.connect_kick_pending = false;
        entry.heard_audio_this_episode = true;
        if manual_request {
            return begin_kick(entry, platform, now, KickReason::Manual);
        }
        return SAMPLE_INTERVAL;
    }

    if manual_request {
        return begin_kick(entry, platform, now, KickReason::Manual);
    }

    // Ngay sau khi mới kết nối 1 giây (SessionSettle), nếu chưa có tiếng chảy qua, đánh thức KS capture pin 1 lần
    if entry.connect_kick_pending {
        if now.saturating_duration_since(seen_at) >= SESSION_SETTLE {
            return begin_kick(entry, platform, now, KickReason::Connected);
        }
        return SAMPLE_INTERVAL;
    }

    if !is_streaming || entry.heard_audio_this_episode {
        entry.silent_samples = 0;
        return SAMPLE_INTERVAL;
    }

    // Điện thoại ĐANG PHÁT (video/nhạc đang chạy: is_streaming == true) nhưng Peak trên Windows == 0!
    entry.silent_samples += 1;
    if entry.silent_samples < SILENT_SAMPLES_BEFORE_KICK {
        return SAMPLE_INTERVAL;
    }

    if let Some(allowed_at) = entry.next_silence_kick_allowed_at {
        if now < allowed_at {
            entry.silent_samples = SILENT_SAMPLES_BEFORE_KICK;
            return SAMPLE_INTERVAL;
        }
    }

    if entry.silence_kicks < MAX_SILENCE_KICKS {
        return begin_kick(entry, platform, now, KickReason::Silence);
    }

    // Tầng bảo vệ cuối: Nếu sau 3 lần đánh thức KS capture pin mà driver BthA2dp.sys vẫn kẹt cứng không ra tiếng,
    // yêu cầu luồng Bluetooth tự động đóng sạch & tạo lại toàn bộ phiên A2DP một lần duy nhất cho đợt phát này!
    if !entry.hard_rebuild_sent_this_episode {
        entry.hard_rebuild_sent_this_episode = true;
        let _ = bt_tx.send(BtCommand::HardRebuildSilentSession(entry.device_id.clone()));
    }

    SAMPLE_INTERVAL
}

fn run_watchdog_thread(rx: Receiver<WatchdogCmd>, bt_tx: Sender<BtCommand>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut platform = AudioPlatform::new();
    let mut entries: HashMap<String, DeviceWatchEntry> = HashMap::new();
    let mut manual_pending = false;

    loop {
        let timeout = if entries.is_empty() {
            // Khi không có điện thoại nào kết nối, ngủ hoàn toàn (0% CPU)
            Duration::from_secs(3600)
        } else {
            let now = Instant::now();
            let mut next_wake = SAMPLE_INTERVAL;
            let keys: Vec<String> = entries.keys().cloned().collect();
            for k in keys {
                if let Some(entry) = entries.get_mut(&k) {
                    let w = step_entry(entry, &mut platform, &bt_tx, now, manual_pending);
                    if w < next_wake {
                        next_wake = w;
                    }
                }
            }
            manual_pending = false;
            next_wake.max(Duration::from_millis(100))
        };

        match rx.recv_timeout(timeout) {
            Ok(WatchdogCmd::SetActiveDevices(desired)) => {
                // Giải phóng Mute cho bất kỳ thiết bị nào vừa ngắt kết nối
                let to_remove: Vec<String> = entries
                    .keys()
                    .filter(|id| !desired.contains(*id))
                    .cloned()
                    .collect();
                for id in to_remove {
                    if let Some(mut old) = entries.remove(&id) {
                        release_entry_mute(&mut old, &platform);
                    }
                    platform.bindings.remove(&id);
                }

                let now = Instant::now();
                for id in desired {
                    entries
                        .entry(id.clone())
                        .or_insert_with(|| DeviceWatchEntry::new(id, now));
                }
            }
            Ok(WatchdogCmd::ManualKickAll) => {
                manual_pending = true;
            }
            Ok(WatchdogCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                for (_, mut entry) in entries.drain() {
                    release_entry_mute(&mut entry, &platform);
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
