use crate::bluetooth::{BtCommand, extract_bt_mac_hex};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionManager2, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart,
    ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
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
const MUTE_HOLD: Duration = Duration::from_millis(1000);
const UNMUTE_SETTLE: Duration = Duration::from_millis(1400);
const SILENT_SAMPLES_BEFORE_KICK: usize = 2;
const MAX_SILENCE_KICKS: usize = 3;

#[derive(Debug, Clone, Copy)]
pub struct AudioStreamState {
    pub volume: f32,
    pub user_muted: bool,
    pub has_active_session: bool,
}

impl Default for AudioStreamState {
    fn default() -> Self {
        Self {
            volume: 1.0,
            user_muted: false,
            has_active_session: false,
        }
    }
}

pub enum WatchdogCmd {
    SetActiveDevices(HashSet<String>),
    SetStreamVolume(f32),
    SetStreamMute(bool),
    ManualKickAll,
    Shutdown,
}

pub struct AudioWatchdogHandle {
    pub tx: Sender<WatchdogCmd>,
    pub state: Arc<Mutex<AudioStreamState>>,
    join_handle: Option<JoinHandle<()>>,
}

impl AudioWatchdogHandle {
    pub fn spawn(bt_tx: Sender<BtCommand>, initial_volume: f32) -> Self {
        let (tx, rx) = mpsc::channel::<WatchdogCmd>();
        let state = Arc::new(Mutex::new(AudioStreamState {
            volume: initial_volume.clamp(0.0, 1.0),
            user_muted: false,
            has_active_session: false,
        }));
        let state_worker = Arc::clone(&state);

        let handle = thread::Builder::new()
            .name("btreceiver-audio-watchdog".to_string())
            .spawn(move || {
                run_watchdog_thread(rx, bt_tx, state_worker, initial_volume.clamp(0.0, 1.0));
            })
            .expect("Failed to spawn audio stream watchdog thread");

        Self {
            tx,
            state,
            join_handle: Some(handle),
        }
    }

    pub fn reconcile(&self, active_ids: HashSet<String>) {
        let _ = self.tx.send(WatchdogCmd::SetActiveDevices(active_ids));
    }

    pub fn set_volume(&self, vol: f32) {
        let clamped = vol.clamp(0.0, 1.0);
        if let Ok(mut st) = self.state.lock() {
            st.volume = clamped;
        }
        let _ = self.tx.send(WatchdogCmd::SetStreamVolume(clamped));
    }

    pub fn set_mute(&self, muted: bool) {
        if let Ok(mut st) = self.state.lock() {
            st.user_muted = muted;
        }
        let _ = self.tx.send(WatchdogCmd::SetStreamMute(muted));
    }

    pub fn current_state(&self) -> AudioStreamState {
        self.state.lock().map(|s| *s).unwrap_or_default()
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
    session_volume: Option<f32>,
    newly_bound: bool,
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

fn extract_loopback_guid(session_identifier: &str) -> Option<&str> {
    let idx = session_identifier.rfind(SESSION_ENDPOINT_MARKER)?;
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

    if let Some(mac_hex) = extract_bt_mac_hex(device_id) {
        if ct_lower.contains(&mac_hex.to_ascii_lowercase()) {
            return true;
        }
    }

    false
}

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

    fn current_default_render_id() -> Option<String> {
        unsafe {
            let enumerator = Self::create_enumerator()?;
            let render = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            device_id_of(&render)
        }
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
                    sample.newly_bound = true;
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
                    if let Ok(level) = vol.GetMasterVolume() {
                        sample.session_volume = Some(level.clamp(0.0, 1.0));
                    }
                }
            }
        }
        sample
    }

    fn set_session_mute(&mut self, device_id: &str, muted: bool) -> bool {
        unsafe {
            let Some(enumerator) = Self::create_enumerator() else {
                return false;
            };
            if !self.bindings.contains_key(device_id) {
                if let Some((b, _)) = Self::discover_binding(&enumerator, device_id) {
                    self.bindings.insert(device_id.to_string(), b);
                }
            }
            let Some(binding) = self.bindings.get(device_id) else {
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

    fn set_session_volume(&mut self, device_id: &str, level: f32) -> bool {
        let clamped = level.clamp(0.0, 1.0);
        unsafe {
            let Some(enumerator) = Self::create_enumerator() else {
                return false;
            };
            if !self.bindings.contains_key(device_id) {
                if let Some((b, _)) = Self::discover_binding(&enumerator, device_id) {
                    self.bindings.insert(device_id.to_string(), b);
                }
            }
            let Some(binding) = self.bindings.get(device_id) else {
                return false;
            };
            let Some((ctrl, _)) = Self::find_session(&enumerator, binding) else {
                return false;
            };
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                return false;
            };
            vol.SetMasterVolume(clamped, std::ptr::null()).is_ok()
        }
    }
}

fn release_entry_mute(entry: &mut DeviceWatchEntry, platform: &mut AudioPlatform, user_muted: bool) {
    if entry.owns_mute {
        entry.owns_mute = false;
        // Chỉ bỏ Mute nếu người dùng không chủ động bấm Mute
        if !user_muted {
            let _ = platform.set_session_mute(&entry.device_id, false);
        }
    }
}

fn begin_kick(
    entry: &mut DeviceWatchEntry,
    platform: &mut AudioPlatform,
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
    desired_volume: f32,
    user_muted: &mut bool,
    any_session_found: &mut bool,
    now: Instant,
    manual_request: bool,
) -> Duration {
    let sample = platform.observe(&entry.device_id);
    if sample.session_found {
        *any_session_found = true;
    }

    // Khi vừa phát hiện phiên loopback %b{guid} lần đầu, áp dụng ngay mức âm lượng riêng đã lưu của người dùng
    if sample.newly_bound && sample.session_found {
        let _ = platform.set_session_volume(&entry.device_id, desired_volume);
        if *user_muted {
            let _ = platform.set_session_mute(&entry.device_id, true);
        }
    }

    match entry.phase {
        KickPhase::KickMuted => {
            let elapsed = now.saturating_duration_since(entry.phase_since);
            if elapsed < MUTE_HOLD && sample.endpoint_found && sample.session_found {
                return MUTE_HOLD - elapsed;
            }
            release_entry_mute(entry, platform, *user_muted);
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
        KickPhase::Observing => {
            // Đồng bộ ngược nếu người dùng tự kéo Mute trong Windows Volume Mixer bên ngoài
            if sample.session_found && !entry.owns_mute {
                *user_muted = sample.session_muted;
            }
        }
    }

    if !sample.endpoint_found || !sample.session_found {
        entry.session_seen_at = None;
        entry.silent_samples = 0;
        entry.was_streaming = false;
        return SAMPLE_INTERVAL;
    }

    let seen_at = *entry.session_seen_at.get_or_insert(now);

    let is_streaming = sample.is_streaming.unwrap_or(false);
    if is_streaming && !entry.was_streaming {
        entry.heard_audio_this_episode = false;
        entry.hard_rebuild_sent_this_episode = false;
        entry.silence_kicks = 0;
        entry.silent_samples = 0;
        entry.next_silence_kick_allowed_at = None;
    }
    entry.was_streaming = is_streaming;

    if *user_muted || sample.session_muted {
        entry.silent_samples = 0;
        entry.connect_kick_pending = false;
        return SAMPLE_INTERVAL;
    }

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

    if !entry.hard_rebuild_sent_this_episode {
        entry.hard_rebuild_sent_this_episode = true;
        let _ = bt_tx.send(BtCommand::HardRebuildSilentSession(entry.device_id.clone()));
    }

    SAMPLE_INTERVAL
}

fn run_watchdog_thread(
    rx: Receiver<WatchdogCmd>,
    bt_tx: Sender<BtCommand>,
    shared_state: Arc<Mutex<AudioStreamState>>,
    initial_volume: f32,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut platform = AudioPlatform::new();
    let mut entries: HashMap<String, DeviceWatchEntry> = HashMap::new();
    let mut desired_volume = initial_volume;
    let mut user_muted = false;
    let mut manual_pending = false;
    let mut last_default_render_id: Option<String> = AudioPlatform::current_default_render_id();

    loop {
        let timeout = if entries.is_empty() {
            if let Ok(mut st) = shared_state.lock() {
                st.has_active_session = false;
            }
            Duration::from_secs(3600)
        } else {
            // --- NÂNG CẤP #3: TỰ ĐỘNG PHÁT HIỆN CẮM/RÚT TAI NGHE HOẶC ĐỔI LOA MẶC ĐỊNH TRÊN PC ---
            let cur_default = AudioPlatform::current_default_render_id();
            if cur_default.is_some() && cur_default != last_default_render_id {
                let prev_present = last_default_render_id.is_some();
                last_default_render_id = cur_default.clone();

                if prev_present {
                    // Cho Audiosrv 400ms để di chuyển session sang thiết bị đầu ra mới
                    thread::sleep(Duration::from_millis(400));
                    platform.bindings.clear();

                    if let Some(target_render_id) = &cur_default {
                        for (dev_id, entry) in entries.iter_mut() {
                            let obs = platform.observe(dev_id);
                            let bound_render = platform
                                .bindings
                                .get(dev_id)
                                .map(|b| b.render_endpoint_id.as_str())
                                .unwrap_or("");

                            if !obs.session_found
                                || (!bound_render.is_empty()
                                    && !bound_render.eq_ignore_ascii_case(target_render_id))
                            {
                                // Windows chưa tự chuyển luồng Bluetooth sang tai nghe/loa mới -> tự động tái tạo kết nối sang loa mới!
                                let _ =
                                    bt_tx.send(BtCommand::HardRebuildSilentSession(dev_id.clone()));
                            } else {
                                // Windows đã chuyển sang loa mới -> áp lại âm lượng riêng & kiểm tra chống kẹt pin
                                let _ = platform.set_session_volume(dev_id, desired_volume);
                                entry.connect_kick_pending = true;
                                entry.session_seen_at = Some(Instant::now());
                            }
                        }
                    }
                }
            }

            let now = Instant::now();
            let mut next_wake = SAMPLE_INTERVAL;
            let mut any_session = false;
            let keys: Vec<String> = entries.keys().cloned().collect();
            for k in keys {
                if let Some(entry) = entries.get_mut(&k) {
                    let w = step_entry(
                        entry,
                        &mut platform,
                        &bt_tx,
                        desired_volume,
                        &mut user_muted,
                        &mut any_session,
                        now,
                        manual_pending,
                    );
                    if w < next_wake {
                        next_wake = w;
                    }
                }
            }
            manual_pending = false;

            if let Ok(mut st) = shared_state.lock() {
                st.volume = desired_volume;
                st.user_muted = user_muted;
                st.has_active_session = any_session;
            }

            next_wake.max(Duration::from_millis(100))
        };

        match rx.recv_timeout(timeout) {
            Ok(WatchdogCmd::SetActiveDevices(desired)) => {
                let to_remove: Vec<String> = entries
                    .keys()
                    .filter(|id| !desired.contains(*id))
                    .cloned()
                    .collect();
                for id in to_remove {
                    if let Some(mut old) = entries.remove(&id) {
                        release_entry_mute(&mut old, &mut platform, false);
                    }
                    platform.bindings.remove(&id);
                }

                if !entries.is_empty() || !desired.is_empty() {
                    last_default_render_id = AudioPlatform::current_default_render_id();
                }

                let now = Instant::now();
                for id in desired {
                    entries
                        .entry(id.clone())
                        .or_insert_with(|| DeviceWatchEntry::new(id, now));
                }
            }
            Ok(WatchdogCmd::SetStreamVolume(vol)) => {
                desired_volume = vol.clamp(0.0, 1.0);
                for id in entries.keys() {
                    let _ = platform.set_session_volume(id, desired_volume);
                }
                if desired_volume > 0.0 && user_muted {
                    user_muted = false;
                    for (id, entry) in entries.iter_mut() {
                        entry.owns_mute = false;
                        entry.phase = KickPhase::Observing;
                        let _ = platform.set_session_mute(id, false);
                    }
                }
                if let Ok(mut st) = shared_state.lock() {
                    st.volume = desired_volume;
                    st.user_muted = user_muted;
                }
            }
            Ok(WatchdogCmd::SetStreamMute(muted)) => {
                user_muted = muted;
                for (id, entry) in entries.iter_mut() {
                    entry.owns_mute = false;
                    entry.phase = KickPhase::Observing;
                    let _ = platform.set_session_mute(id, muted);
                }
                if let Ok(mut st) = shared_state.lock() {
                    st.user_muted = user_muted;
                }
            }
            Ok(WatchdogCmd::ManualKickAll) => {
                manual_pending = true;
            }
            Ok(WatchdogCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                for (_, mut entry) in entries.drain() {
                    release_entry_mute(&mut entry, &mut platform, false);
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}
