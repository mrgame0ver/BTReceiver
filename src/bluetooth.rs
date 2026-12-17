use crate::audio_watchdog::AudioWatchdogHandle;
use crate::config::AppConfig;
use crate::i18n::Language;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, IInspectable};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationUpdate, DeviceWatcher,
};
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Audio::{
    AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus,
    AudioPlaybackConnectionState,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_BT_UPDATED: u32 = WM_APP + 10;

/// Khoảng nghỉ chuẩn (1500ms) sau khi đóng một phiên AudioPlaybackConnection trước khi mở lại,
/// đảm bảo Windows Audiosrv và Bluetooth Audio HAL trên điện thoại giải phóng hoàn toàn kênh cũ.
const CLOSE_BARRIER_COOLDOWN: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceConnStatus {
    Disconnected,
    Connecting,
    WaitingAuto,
    Connected,
    PausedByUser,
}

#[derive(Debug, Clone)]
pub struct BtDeviceItem {
    pub id: String,
    pub name: String,
    pub status: DeviceConnStatus,
    pub auto_remembered: bool,
}

#[derive(Debug, Clone)]
pub struct BtSnapshot {
    pub language: Language,
    pub devices: Vec<BtDeviceItem>,
    pub auto_reconnect_enabled: bool,
    pub any_connected: bool,
    pub connected_names: Vec<String>,
    pub bt_unavailable: bool,
}

impl Default for BtSnapshot {
    fn default() -> Self {
        Self {
            language: Language::English,
            devices: Vec::new(),
            auto_reconnect_enabled: true,
            any_connected: false,
            connected_names: Vec::new(),
            bt_unavailable: false,
        }
    }
}

#[derive(Debug)]
pub enum BtCommand {
    SetNotifyHwnd(isize),
    SetLanguage(Language),
    RefreshDevices,
    ConnectDevice(String),
    DisconnectDevice(String),
    ResetActiveAudio,
    ToggleDeviceAuto(String),
    SetGlobalAutoReconnect(bool),
    InternalStateChanged(String),
    InternalBtLinkChanged(String),
    HardRebuildSilentSession(String),
    WakeFromSuspend,
    Shutdown,
}

struct ManagedConnection {
    conn: AudioPlaybackConnection,
    token: EventRegistrationToken,
    /// Đã gọi OpenAsync() thành công trên chính instance này chưa
    explicitly_opened: bool,
    consecutive_failures: u32,
}

impl Drop for ManagedConnection {
    fn drop(&mut self) {
        let _ = self.conn.RemoveStateChanged(self.token);
        let _ = self.conn.Close();
    }
}

/// Theo dõi trực tiếp liên kết phần cứng Bluetooth ACL (`BluetoothDevice.ConnectionStatus`)
/// để phát hiện điện thoại tắt Bluetooth hoặc đi ra khỏi vùng phủ sóng TỨC THÌ (< 0.3s),
/// khắc phục hoàn toàn việc `AudioPlaybackConnection.State()` bị treo ở trạng thái Opened suốt 30 giây.
struct BtLinkMonitor {
    dev: BluetoothDevice,
    token: EventRegistrationToken,
}

impl BtLinkMonitor {
    fn is_acl_disconnected(&self) -> bool {
        self.dev.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Disconnected)
    }

    fn is_acl_connected(&self) -> bool {
        self.dev.ConnectionStatus().ok() == Some(BluetoothConnectionStatus::Connected)
    }
}

impl Drop for BtLinkMonitor {
    fn drop(&mut self) {
        let _ = self.dev.RemoveConnectionStatusChanged(self.token);
        let _ = self.dev.Close();
    }
}

pub struct BtController {
    pub tx: Sender<BtCommand>,
    pub snapshot: Arc<Mutex<BtSnapshot>>,
    join_handle: Option<JoinHandle<()>>,
}

impl BtController {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<BtCommand>();
        let initial_cfg = AppConfig::load();
        let snapshot = Arc::new(Mutex::new(BtSnapshot {
            language: initial_cfg.language,
            auto_reconnect_enabled: initial_cfg.auto_reconnect,
            ..BtSnapshot::default()
        }));

        let tx_worker = tx.clone();
        let snap_worker = Arc::clone(&snapshot);

        let handle = thread::Builder::new()
            .name("btreceiver-worker".to_string())
            .spawn(move || {
                run_bt_worker(rx, tx_worker, snap_worker);
            })
            .expect("Failed to spawn Bluetooth worker thread");

        Self {
            tx,
            snapshot,
            join_handle: Some(handle),
        }
    }

    /// Đóng sạch toàn bộ kết nối A2DP và chờ luồng worker hoàn tất giải phóng trước khi thoát tiến trình
    pub fn shutdown(&mut self) {
        let _ = self.tx.send(BtCommand::Shutdown);
        if let Some(jh) = self.join_handle.take() {
            let _ = jh.join();
        }
    }
}

/// Trích xuất chuỗi 12 ký tự hex của địa chỉ MAC Bluetooth từ đường dẫn A2DP KS Interface của Windows.
/// Ví dụ: `\\?\BTHENUM#...#8&2c50ba28&2&E441D46BF250_C00000000#{...}\SNK` -> `Some("E441D46BF250")`
pub fn extract_bt_mac_hex(a2dp_device_id: &str) -> Option<String> {
    for part in a2dp_device_id.split(&['#', '&'][..]) {
        let candidate = part.split('_').next().unwrap_or("");
        if candidate.len() == 12 && candidate.chars().all(|c| c.is_ascii_hexdigit()) {
            if u64::from_str_radix(candidate, 16).unwrap_or(0) != 0 {
                return Some(candidate.to_ascii_uppercase());
            }
        }
    }
    None
}

fn create_bt_link_monitor(
    a2dp_id: &str,
    device_name: &str,
    tx_events: &Sender<BtCommand>,
) -> Option<BtLinkMonitor> {
    let bt_dev = if let Some(mac_hex) = extract_bt_mac_hex(a2dp_id) {
        let addr = u64::from_str_radix(&mac_hex, 16).ok()?;
        BluetoothDevice::FromBluetoothAddressAsync(addr)
            .ok()?
            .get()
            .ok()
    } else {
        None
    }
    .or_else(|| {
        // Dự phòng: tìm theo tên trong danh sách BluetoothDevice nếu định dạng ID khác thường
        let sel = BluetoothDevice::GetDeviceSelector().ok()?;
        let coll = DeviceInformation::FindAllAsyncAqsFilter(&sel)
            .ok()?
            .get()
            .ok()?;
        for i in 0..coll.Size().unwrap_or(0) {
            if let Ok(info) = coll.GetAt(i) {
                if info.Name().map(|s| s.to_string_lossy()).unwrap_or_default() == device_name {
                    if let Ok(id) = info.Id() {
                        if let Ok(op) = BluetoothDevice::FromIdAsync(&id) {
                            if let Ok(dev) = op.get() {
                                return Some(dev);
                            }
                        }
                    }
                }
            }
        }
        None
    })?;

    let id_owned = a2dp_id.to_string();
    let tx_clone = tx_events.clone();
    let handler =
        TypedEventHandler::<BluetoothDevice, IInspectable>::new(move |_sender, _args| {
            let _ = tx_clone.send(BtCommand::InternalBtLinkChanged(id_owned.clone()));
            Ok(())
        });

    let token = bt_dev.ConnectionStatusChanged(&handler).ok()?;
    Some(BtLinkMonitor { dev: bt_dev, token })
}

fn notify_ui(hwnd_raw: isize) {
    if hwnd_raw != 0 {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(hwnd, WM_BT_UPDATED, WPARAM(0), LPARAM(0));
        }
    }
}

fn enumerate_paired_phones(fallback_name: &str) -> Result<Vec<(String, String)>, ()> {
    let selector = AudioPlaybackConnection::GetDeviceSelector().map_err(|_| ())?;
    let op = DeviceInformation::FindAllAsyncAqsFilter(&selector).map_err(|_| ())?;
    let coll = op.get().map_err(|_| ())?;

    let count = coll.Size().unwrap_or(0);
    let mut list = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(info) = coll.GetAt(i) {
            let id = info.Id().map(|s| s.to_string_lossy()).unwrap_or_default();
            let mut name = info.Name().map(|s| s.to_string_lossy()).unwrap_or_default();
            if name.trim().is_empty() {
                name = fallback_name.to_string();
            }
            if !id.is_empty() {
                list.push((id, name));
            }
        }
    }
    Ok(list)
}

fn wait_close_barrier(device_id: &str, last_closed_at: &HashMap<String, Instant>) {
    if let Some(closed_ts) = last_closed_at.get(device_id) {
        let elapsed = closed_ts.elapsed();
        if elapsed < CLOSE_BARRIER_COOLDOWN {
            thread::sleep(CLOSE_BARRIER_COOLDOWN - elapsed);
        }
    }
}

/// Tạo mới `AudioPlaybackConnection` và gọi `StartAsync().get()` ĐÚNG MỘT LẦN DUY NHẤT.
fn create_started_connection(
    device_id: &str,
    tx_events: &Sender<BtCommand>,
) -> Option<ManagedConnection> {
    let h_id = HSTRING::from(device_id);
    let conn = AudioPlaybackConnection::TryCreateFromId(&h_id).ok()?;

    let id_owned = device_id.to_string();
    let tx_clone = tx_events.clone();
    let handler = TypedEventHandler::<AudioPlaybackConnection, IInspectable>::new(
        move |_sender, _args| {
            let _ = tx_clone.send(BtCommand::InternalStateChanged(id_owned.clone()));
            Ok(())
        },
    );

    let token = conn.StateChanged(&handler).ok()?;

    if let Ok(async_act) = conn.StartAsync() {
        let _ = async_act.get();
    } else {
        let _ = conn.Start();
    }

    Some(ManagedConnection {
        conn,
        token,
        explicitly_opened: false,
        consecutive_failures: 0,
    })
}

fn try_open_async(mc: &mut ManagedConnection) -> Result<AudioPlaybackConnectionOpenResultStatus, ()> {
    let status = if let Ok(op) = mc.conn.OpenAsync() {
        let res = op.get().map_err(|_| ())?;
        res.Status().map_err(|_| ())?
    } else {
        let res = mc.conn.Open().map_err(|_| ())?;
        res.Status().map_err(|_| ())?
    };
    if status == AudioPlaybackConnectionOpenResultStatus::Success {
        mc.explicitly_opened = true;
    }
    Ok(status)
}

/// Kiểm tra một thiết bị có thực sự đang kết nối cả A2DP lẫn Bluetooth ACL phần cứng hay không.
fn is_truly_connected(
    id: &str,
    connections: &HashMap<String, ManagedConnection>,
    bt_monitors: &HashMap<String, BtLinkMonitor>,
) -> bool {
    let a2dp_open = connections
        .get(id)
        .and_then(|mc| mc.conn.State().ok())
        .map(|st| st == AudioPlaybackConnectionState::Opened)
        .unwrap_or(false);
    if !a2dp_open {
        return false;
    }
    // Nếu BluetoothDevice ACL báo đã Disconnected thì A2DP State đang bị treo cũ -> coi là đã ngắt!
    if let Some(mon) = bt_monitors.get(id) {
        if mon.is_acl_disconnected() {
            return false;
        }
    }
    true
}

/// Thực hiện kết nối A2DP đơn pha sạch sẽ (có retry ngắn nếu gặp lỗi chuyển tiếp tạm thời).
/// Việc khôi phục luồng WASAPI/KS nếu bị câm tiếng được đảm nhận hoàn toàn bởi `AudioWatchdogHandle`
/// mà không bao giờ phải đóng/mở giật cục kết nối Bluetooth trên điện thoại.
fn open_clean_connection(
    id: &str,
    connections: &mut HashMap<String, ManagedConnection>,
    last_closed_at: &mut HashMap<String, Instant>,
    tx_events: &Sender<BtCommand>,
) -> bool {
    // Nếu đang có sẵn một passive listener chưa mở, dùng luôn hoặc tạo mới sau CloseBarrierCooldown
    if let Some(existing) = connections.get_mut(id) {
        if let Ok(st) = try_open_async(existing) {
            if st == AudioPlaybackConnectionOpenResultStatus::Success
                || existing.conn.State().ok() == Some(AudioPlaybackConnectionState::Opened)
            {
                existing.explicitly_opened = true;
                existing.consecutive_failures = 0;
                return true;
            }
        }
        // Nếu instance cũ bị lỗi trạng thái, đóng sạch và chờ đủ CloseBarrierCooldown rồi tạo mới
        connections.remove(id);
        last_closed_at.insert(id.to_string(), Instant::now());
    }

    wait_close_barrier(id, last_closed_at);

    for attempt in 0..2 {
        let Some(mut mc) = create_started_connection(id, tx_events) else {
            return false;
        };

        match try_open_async(&mut mc) {
            Ok(st) => {
                if st == AudioPlaybackConnectionOpenResultStatus::Success
                    || mc.conn.State().ok() == Some(AudioPlaybackConnectionState::Opened)
                {
                    mc.explicitly_opened = true;
                    connections.insert(id.to_string(), mc);
                    return true;
                }
                drop(mc);
                last_closed_at.insert(id.to_string(), Instant::now());
                if st != AudioPlaybackConnectionOpenResultStatus::UnknownFailure || attempt == 1 {
                    break;
                }
            }
            Err(()) => {
                drop(mc);
                last_closed_at.insert(id.to_string(), Instant::now());
                if attempt == 1 {
                    break;
                }
            }
        }
        thread::sleep(CLOSE_BARRIER_COOLDOWN);
    }

    false
}

fn run_bt_worker(
    rx: Receiver<BtCommand>,
    tx_self: Sender<BtCommand>,
    snapshot: Arc<Mutex<BtSnapshot>>,
) {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let mut watchdog = AudioWatchdogHandle::spawn(tx_self.clone());
    let mut config = AppConfig::load();
    let mut hwnd_raw: isize = 0;

    let mut paired: Vec<(String, String)> = Vec::new();
    let mut bt_unavailable = false;
    let mut connections: HashMap<String, ManagedConnection> = HashMap::new();
    let mut bt_monitors: HashMap<String, BtLinkMonitor> = HashMap::new();
    let mut last_closed_at: HashMap<String, Instant> = HashMap::new();

    let mut connecting_id: Option<String> = None;
    let mut paused_by_user: HashSet<String> = HashSet::new();

    let mut last_disconnect_or_boot = Instant::now();
    let mut last_auto_attempt = Instant::now()
        .checked_sub(Duration::from_secs(60))
        .unwrap_or_else(Instant::now);

    let _watcher: Option<DeviceWatcher> = (|| -> Option<DeviceWatcher> {
        let selector = AudioPlaybackConnection::GetDeviceSelector().ok()?;
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&selector).ok()?;

        let tx_add = tx_self.clone();
        let _ = watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
            move |_, _| {
                let _ = tx_add.send(BtCommand::RefreshDevices);
                Ok(())
            },
        ));

        let tx_rem = tx_self.clone();
        let _ = watcher.Removed(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, _| {
                let _ = tx_rem.send(BtCommand::RefreshDevices);
                Ok(())
            }),
        );

        let tx_upd = tx_self.clone();
        let _ = watcher.Updated(
            &TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, _| {
                let _ = tx_upd.send(BtCommand::RefreshDevices);
                Ok(())
            }),
        );

        let _ = watcher.Start();
        Some(watcher)
    })();

    let refresh_and_arm = |paired: &mut Vec<(String, String)>,
                           bt_unavailable: &mut bool,
                           connections: &mut HashMap<String, ManagedConnection>,
                           bt_monitors: &mut HashMap<String, BtLinkMonitor>,
                           last_closed_at: &HashMap<String, Instant>,
                           config: &mut AppConfig,
                           paused_by_user: &HashSet<String>| {
        let fallback_name = config.language.strings().fallback_device_name;
        match enumerate_paired_phones(fallback_name) {
            Ok(mut list) => {
                *bt_unavailable = false;
                list.sort_by(|a, b| {
                    let a_last = config.last_connected_id.as_deref() == Some(a.0.as_str());
                    let b_last = config.last_connected_id.as_deref() == Some(b.0.as_str());
                    let a_rem = config.remembered_devices.contains(&a.0);
                    let b_rem = config.remembered_devices.contains(&b.0);
                    b_last
                        .cmp(&a_last)
                        .then_with(|| b_rem.cmp(&a_rem))
                        .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
                });

                if config.remembered_devices.is_empty() && list.len() == 1 {
                    config.remember_device(&list[0].0);
                }

                let valid_ids: HashSet<String> = list.iter().map(|(id, _)| id.clone()).collect();
                connections.retain(|id, _| valid_ids.contains(id));
                bt_monitors.retain(|id, _| valid_ids.contains(id));

                // Đảm bảo mọi thiết bị ghép đôi đều có BtLinkMonitor để nhận biết ngắt/nối ACL tức thì
                for (id, name) in &list {
                    if !bt_monitors.contains_key(id) {
                        if let Some(mon) = create_bt_link_monitor(id, name, &tx_self) {
                            bt_monitors.insert(id.clone(), mon);
                        }
                    }
                }

                if config.auto_reconnect {
                    for (id, _) in &list {
                        let cooled_down = last_closed_at
                            .get(id)
                            .map(|t| t.elapsed() >= CLOSE_BARRIER_COOLDOWN)
                            .unwrap_or(true);
                        if cooled_down
                            && config.remembered_devices.contains(id)
                            && !paused_by_user.contains(id)
                            && !connections.contains_key(id)
                        {
                            if let Some(mut mc) = create_started_connection(id, &tx_self) {
                                // QUAN TRỌNG (Khắc phục lỗi đóng app rồi mở lại bị báo Connected sẵn nhưng câm tiếng):
                                // Nếu ngay khi tạo xong StartAsync() mà Windows báo thiết bị đang Opened sẵn ở tầng driver
                                // (hoặc ACL đang Connected), bắt buộc gọi luôn OpenAsync() để gắn phiên Audiosrv vào tiến trình mới!
                                let already_open = mc.conn.State().ok()
                                    == Some(AudioPlaybackConnectionState::Opened)
                                    || bt_monitors
                                        .get(id)
                                        .map(|m| m.is_acl_connected())
                                        .unwrap_or(false);
                                if already_open {
                                    let _ = try_open_async(&mut mc);
                                }
                                connections.insert(id.clone(), mc);
                            }
                        }
                    }
                }

                *paired = list;
            }
            Err(()) => {
                *bt_unavailable = true;
            }
        }
    };

    let publish_snapshot = |paired: &[(String, String)],
                            bt_unavailable: bool,
                            connections: &HashMap<String, ManagedConnection>,
                            bt_monitors: &HashMap<String, BtLinkMonitor>,
                            watchdog: &AudioWatchdogHandle,
                            config: &AppConfig,
                            connecting_id: &Option<String>,
                            paused_by_user: &HashSet<String>,
                            hwnd_raw: isize| {
        let mut items = Vec::with_capacity(paired.len());
        let mut connected_names = Vec::new();
        let mut connected_ids = HashSet::new();

        for (id, name) in paired {
            let is_open = is_truly_connected(id, connections, bt_monitors);
            let auto_rem = config.remembered_devices.contains(id);

            let status = if connecting_id.as_deref() == Some(id.as_str()) {
                DeviceConnStatus::Connecting
            } else if is_open {
                connected_names.push(name.clone());
                connected_ids.insert(id.clone());
                DeviceConnStatus::Connected
            } else if paused_by_user.contains(id) {
                DeviceConnStatus::PausedByUser
            } else if config.auto_reconnect && auto_rem {
                DeviceConnStatus::WaitingAuto
            } else {
                DeviceConnStatus::Disconnected
            };

            items.push(BtDeviceItem {
                id: id.clone(),
                name: name.clone(),
                status,
                auto_remembered: auto_rem,
            });
        }

        // Đồng bộ danh sách thiết bị đang kết nối sang AudioWatchdog để theo dõi & cứu kẹt tiếng tự động
        watchdog.reconcile(connected_ids);

        let any_connected = !connected_names.is_empty();

        if let Ok(mut snap) = snapshot.lock() {
            snap.language = config.language;
            snap.devices = items;
            snap.auto_reconnect_enabled = config.auto_reconnect;
            snap.any_connected = any_connected;
            snap.connected_names = connected_names;
            snap.bt_unavailable = bt_unavailable;
        }
        notify_ui(hwnd_raw);
    };

    refresh_and_arm(
        &mut paired,
        &mut bt_unavailable,
        &mut connections,
        &mut bt_monitors,
        &last_closed_at,
        &mut config,
        &paused_by_user,
    );
    publish_snapshot(
        &paired,
        bt_unavailable,
        &connections,
        &bt_monitors,
        &watchdog,
        &config,
        &connecting_id,
        &paused_by_user,
        hwnd_raw,
    );

    loop {
        match rx.recv_timeout(Duration::from_millis(1000)) {
            Ok(cmd) => match cmd {
                BtCommand::Shutdown => {
                    // 1. Tắt watchdog trước và khôi phục mọi trạng thái Mute (nếu có)
                    watchdog.shutdown();
                    // 2. Đóng tường minh toàn bộ phiên AudioPlaybackConnection & BluetoothDevice trước khi thoát app
                    connections.clear();
                    bt_monitors.clear();
                    // Chờ ngắn 150ms để lệnh RPC Close() gửi hoàn tất sang Audiosrv
                    thread::sleep(Duration::from_millis(150));
                    break;
                }

                BtCommand::SetNotifyHwnd(h) => {
                    hwnd_raw = h;
                    notify_ui(hwnd_raw);
                }

                BtCommand::SetLanguage(lang) => {
                    if config.language != lang {
                        config.language = lang;
                        config.save();
                        publish_snapshot(
                            &paired,
                            bt_unavailable,
                            &connections,
                            &bt_monitors,
                            &watchdog,
                            &config,
                            &connecting_id,
                            &paused_by_user,
                            hwnd_raw,
                        );
                    }
                }

                BtCommand::WakeFromSuspend => {
                    for id in connections.keys() {
                        last_closed_at.insert(id.clone(), Instant::now());
                    }
                    connections.clear();
                    bt_monitors.clear();
                    last_disconnect_or_boot = Instant::now();
                    last_auto_attempt = Instant::now()
                        .checked_sub(Duration::from_secs(60))
                        .unwrap_or_else(Instant::now);
                    refresh_and_arm(
                        &mut paired,
                        &mut bt_unavailable,
                        &mut connections,
                        &mut bt_monitors,
                        &last_closed_at,
                        &mut config,
                        &paused_by_user,
                    );
                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::RefreshDevices => {
                    refresh_and_arm(
                        &mut paired,
                        &mut bt_unavailable,
                        &mut connections,
                        &mut bt_monitors,
                        &last_closed_at,
                        &mut config,
                        &paused_by_user,
                    );
                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::ConnectDevice(id) => {
                    paused_by_user.remove(&id);
                    config.remember_device(&id);
                    connecting_id = Some(id.clone());
                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );

                    let ok = open_clean_connection(
                        &id,
                        &mut connections,
                        &mut last_closed_at,
                        &tx_self,
                    );

                    connecting_id = None;
                    if ok {
                        config.remember_device(&id);
                    } else {
                        last_disconnect_or_boot = Instant::now();
                        last_auto_attempt = Instant::now();
                    }

                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::DisconnectDevice(id) => {
                    paused_by_user.insert(id.clone());
                    if connections.remove(&id).is_some() {
                        last_closed_at.insert(id, Instant::now());
                    }
                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::ResetActiveAudio => {
                    // Đánh thức ngay lập tức KS capture pin qua Watchdog mà không cần ngắt kết nối Bluetooth
                    watchdog.manual_kick();
                }

                BtCommand::HardRebuildSilentSession(id) => {
                    // Tầng cứu hộ cuối khi driver BthA2dp.sys kẹt cứng sau 3 lần kick KS capture pin:
                    // đóng sạch hoàn toàn phiên A2DP, đợi đủ 1500ms CloseBarrierCooldown rồi mở lại phiên mới
                    if connections.contains_key(&id) && !paused_by_user.contains(&id) {
                        connecting_id = Some(id.clone());
                        connections.remove(&id);
                        last_closed_at.insert(id.clone(), Instant::now());
                        publish_snapshot(
                            &paired,
                            bt_unavailable,
                            &connections,
                            &bt_monitors,
                            &watchdog,
                            &config,
                            &connecting_id,
                            &paused_by_user,
                            hwnd_raw,
                        );

                        let _ = open_clean_connection(
                            &id,
                            &mut connections,
                            &mut last_closed_at,
                            &tx_self,
                        );
                        connecting_id = None;
                        publish_snapshot(
                            &paired,
                            bt_unavailable,
                            &connections,
                            &bt_monitors,
                            &watchdog,
                            &config,
                            &connecting_id,
                            &paused_by_user,
                            hwnd_raw,
                        );
                    }
                }

                BtCommand::ToggleDeviceAuto(id) => {
                    let enabled = config.toggle_remember_device(&id);
                    if enabled {
                        paused_by_user.remove(&id);
                        let cooled_down = last_closed_at
                            .get(&id)
                            .map(|t| t.elapsed() >= CLOSE_BARRIER_COOLDOWN)
                            .unwrap_or(true);
                        if cooled_down && config.auto_reconnect && !connections.contains_key(&id) {
                            if let Some(mc) = create_started_connection(&id, &tx_self) {
                                connections.insert(id.clone(), mc);
                            }
                        }
                        last_disconnect_or_boot = Instant::now();
                        last_auto_attempt = Instant::now()
                            .checked_sub(Duration::from_secs(60))
                            .unwrap_or_else(Instant::now);
                    } else {
                        let is_open = is_truly_connected(&id, &connections, &bt_monitors);
                        if !is_open && connections.remove(&id).is_some() {
                            last_closed_at.insert(id, Instant::now());
                        }
                    }
                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::SetGlobalAutoReconnect(enable) => {
                    config.auto_reconnect = enable;
                    config.save();
                    if enable {
                        paused_by_user.clear();
                        last_disconnect_or_boot = Instant::now();
                        last_auto_attempt = Instant::now()
                            .checked_sub(Duration::from_secs(60))
                            .unwrap_or_else(Instant::now);
                        refresh_and_arm(
                            &mut paired,
                            &mut bt_unavailable,
                            &mut connections,
                            &mut bt_monitors,
                            &last_closed_at,
                            &mut config,
                            &paused_by_user,
                        );
                    }
                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::InternalBtLinkChanged(id) => {
                    let acl_disconnected = bt_monitors
                        .get(&id)
                        .map(|m| m.is_acl_disconnected())
                        .unwrap_or(false);
                    let acl_connected = bt_monitors
                        .get(&id)
                        .map(|m| m.is_acl_connected())
                        .unwrap_or(false);

                    if acl_disconnected {
                        // Điện thoại vừa tắt Bluetooth hoặc đi ra khỏi vùng phủ sóng!
                        // Đóng ngay lập tức AudioPlaybackConnection cũ thay vì chờ 30s timeout của Audiosrv!
                        if connections.remove(&id).is_some() {
                            last_closed_at.insert(id.clone(), Instant::now());
                        }
                        last_disconnect_or_boot = Instant::now();
                        last_auto_attempt = Instant::now()
                            .checked_sub(Duration::from_secs(3))
                            .unwrap_or_else(Instant::now);
                    } else if acl_connected {
                        // Điện thoại vừa quay lại vùng phủ sóng và nối lại ACL!
                        // Đánh thức chu kỳ auto-reconnect ngay lập tức!
                        if config.auto_reconnect
                            && config.remembered_devices.contains(&id)
                            && !paused_by_user.contains(&id)
                        {
                            last_disconnect_or_boot = Instant::now();
                            last_auto_attempt = Instant::now()
                                .checked_sub(Duration::from_secs(60))
                                .unwrap_or_else(Instant::now);
                        }
                    }

                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }

                BtCommand::InternalStateChanged(id) => {
                    let is_now_open = is_truly_connected(&id, &connections, &bt_monitors);

                    if is_now_open {
                        paused_by_user.remove(&id);
                        config.remember_device(&id);
                        // Nếu điện thoại chủ động kết nối thụ động từ menu điện thoại (explicitly_opened == false),
                        // gọi thêm OpenAsync() để đảm bảo Audiosrv kích hoạt trọn vẹn đường dẫn render!
                        if let Some(mc) = connections.get_mut(&id) {
                            if !mc.explicitly_opened {
                                let _ = try_open_async(mc);
                            }
                        }
                    } else {
                        if connections.remove(&id).is_some() {
                            last_closed_at.insert(id.clone(), Instant::now());
                        }
                        last_disconnect_or_boot = Instant::now();
                        last_auto_attempt = Instant::now()
                            .checked_sub(Duration::from_secs(3))
                            .unwrap_or_else(Instant::now);
                    }

                    publish_snapshot(
                        &paired,
                        bt_unavailable,
                        &connections,
                        &bt_monitors,
                        &watchdog,
                        &config,
                        &connecting_id,
                        &paused_by_user,
                        hwnd_raw,
                    );
                }
            },
            Err(RecvTimeoutError::Disconnected) => {
                watchdog.shutdown();
                connections.clear();
                bt_monitors.clear();
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        // Kiểm tra định kỳ mỗi giây: Nếu có kết nối nào mà AudioPlaybackConnection vẫn tưởng Opened
        // nhưng BluetoothDevice ACL phần cứng đã Disconnected -> dọn sạch ngay lập tức!
        let stale_ids: Vec<String> = connections
            .iter()
            .filter_map(|(id, mc)| {
                let apc_open = mc.conn.State().ok() == Some(AudioPlaybackConnectionState::Opened);
                let acl_dead = bt_monitors
                    .get(id)
                    .map(|m| m.is_acl_disconnected())
                    .unwrap_or(false);
                if apc_open && acl_dead {
                    Some(id.clone())
                } else {
                    None
                }
            })
            .collect();

        if !stale_ids.is_empty() {
            for id in stale_ids {
                connections.remove(&id);
                last_closed_at.insert(id, Instant::now());
            }
            last_disconnect_or_boot = Instant::now();
            publish_snapshot(
                &paired,
                bt_unavailable,
                &connections,
                &bt_monitors,
                &watchdog,
                &config,
                &connecting_id,
                &paused_by_user,
                hwnd_raw,
            );
        }

        // --- VÒNG LẶP TỰ ĐỘNG KẾT NỐI LẠI & GÀI PASSIVE LISTENER ---
        if !config.auto_reconnect || paired.is_empty() {
            continue;
        }

        for (id, _) in &paired {
            if config.remembered_devices.contains(id)
                && !paused_by_user.contains(id)
                && !connections.contains_key(id)
            {
                let cooled_down = last_closed_at
                    .get(id)
                    .map(|t| t.elapsed() >= CLOSE_BARRIER_COOLDOWN)
                    .unwrap_or(true);
                if cooled_down {
                    if let Some(mc) = create_started_connection(id, &tx_self) {
                        connections.insert(id.clone(), mc);
                    }
                }
            }
        }

        let any_already_open = paired
            .iter()
            .any(|(id, _)| is_truly_connected(id, &connections, &bt_monitors));
        if any_already_open {
            continue;
        }

        let away_duration = last_disconnect_or_boot.elapsed();
        let retry_interval = if away_duration < Duration::from_secs(180) {
            Duration::from_secs(5)
        } else if away_duration < Duration::from_secs(900) {
            Duration::from_secs(8)
        } else {
            Duration::from_secs(12)
        };

        if last_auto_attempt.elapsed() < retry_interval {
            continue;
        }

        let mut candidates: Vec<String> = paired
            .iter()
            .map(|(id, _)| id.clone())
            .filter(|id| config.remembered_devices.contains(id) && !paused_by_user.contains(id))
            .collect();

        if candidates.is_empty() {
            continue;
        }

        candidates.sort_by_key(|id| {
            if config.last_connected_id.as_deref() == Some(id.as_str()) {
                0usize
            } else {
                1usize
            }
        });

        for id in candidates {
            if !connections.contains_key(&id) {
                wait_close_barrier(&id, &last_closed_at);
                if let Some(mc) = create_started_connection(&id, &tx_self) {
                    connections.insert(id.clone(), mc);
                }
            }

            let mut opened_now = false;
            let mut need_refresh_instance = false;

            if let Some(mc) = connections.get_mut(&id) {
                match try_open_async(mc) {
                    Ok(st) => {
                        if st == AudioPlaybackConnectionOpenResultStatus::Success
                            || (mc.conn.State().ok() == Some(AudioPlaybackConnectionState::Opened)
                                && !bt_monitors
                                    .get(&id)
                                    .map(|m| m.is_acl_disconnected())
                                    .unwrap_or(false))
                        {
                            opened_now = true;
                            mc.consecutive_failures = 0;
                        } else {
                            mc.consecutive_failures += 1;
                            if mc.consecutive_failures >= 3
                                || st == AudioPlaybackConnectionOpenResultStatus::UnknownFailure
                            {
                                need_refresh_instance = true;
                            }
                        }
                    }
                    Err(()) => {
                        need_refresh_instance = true;
                    }
                }
            }

            if opened_now {
                config.remember_device(&id);
                publish_snapshot(
                    &paired,
                    bt_unavailable,
                    &connections,
                    &bt_monitors,
                    &watchdog,
                    &config,
                    &connecting_id,
                    &paused_by_user,
                    hwnd_raw,
                );
                break;
            } else if need_refresh_instance {
                if connections.remove(&id).is_some() {
                    last_closed_at.insert(id, Instant::now());
                }
            }
        }

        last_auto_attempt = Instant::now();
    }
}
