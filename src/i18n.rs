use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "vi")]
    Vietnamese,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "ko")]
    Korean,
    #[serde(rename = "zh")]
    ChineseSimplified,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "fr")]
    French,
}

impl Default for Language {
    fn default() -> Self {
        Self::English
    }
}

impl Language {
    pub const ALL: [Language; 8] = [
        Language::English,
        Language::Vietnamese,
        Language::Japanese,
        Language::Korean,
        Language::ChineseSimplified,
        Language::Spanish,
        Language::German,
        Language::French,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Language::English => "EN",
            Language::Vietnamese => "VI",
            Language::Japanese => "JA",
            Language::Korean => "KO",
            Language::ChineseSimplified => "ZH",
            Language::Spanish => "ES",
            Language::German => "DE",
            Language::French => "FR",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Vietnamese => "Tiếng Việt",
            Language::Japanese => "日本語",
            Language::Korean => "한국어",
            Language::ChineseSimplified => "简体中文",
            Language::Spanish => "Español",
            Language::German => "Deutsch",
            Language::French => "Français",
        }
    }

    pub fn strings(self) -> &'static Strings {
        match self {
            Language::English => &EN,
            Language::Vietnamese => &VI,
            Language::Japanese => &JA,
            Language::Korean => &KO,
            Language::ChineseSimplified => &ZH,
            Language::Spanish => &ES,
            Language::German => &DE,
            Language::French => &FR,
        }
    }
}

pub struct Strings {
    pub header_devices: &'static str,
    pub btn_refresh: &'static str,
    pub btn_connect: &'static str,
    pub btn_disconnect: &'static str,
    pub chk_auto_short: &'static str,
    pub status_connected: &'static str,
    pub status_connecting: &'static str,
    pub status_waiting_auto: &'static str,
    pub status_paused: &'static str,
    pub status_disconnected: &'static str,
    pub empty_no_devices: &'static str,
    pub empty_bt_error: &'static str,
    pub volume_muted: &'static str,
    pub opt_auto_reconnect: &'static str,
    pub opt_start_with_windows: &'static str,
    pub tray_open: &'static str,
    pub tray_mute_stream: &'static str,
    pub tray_reset_audio: &'static str,
    pub tray_language: &'static str,
    pub tray_exit: &'static str,
    pub tooltip_connected_prefix: &'static str,
    pub tooltip_waiting: &'static str,
    pub tooltip_idle: &'static str,
    pub fallback_device_name: &'static str,
}

static EN: Strings = Strings {
    header_devices: "Bluetooth Devices",
    btn_refresh: "Refresh",
    btn_connect: "Connect",
    btn_disconnect: "Disconnect",
    chk_auto_short: "Auto",
    status_connected: "Audio connected",
    status_connecting: "Connecting...",
    status_waiting_auto: "Waiting in background",
    status_paused: "Paused",
    status_disconnected: "Not connected",
    empty_no_devices: "No paired Bluetooth phones found",
    empty_bt_error: "Bluetooth unavailable (Windows 10 2004+ required)",
    volume_muted: "Muted",
    opt_auto_reconnect: "Auto-reconnect when in range",
    opt_start_with_windows: "Start minimized with Windows",
    tray_open: "Open BTReceiver",
    tray_mute_stream: "Mute Phone Audio",
    tray_reset_audio: "Refresh Audio Stream",
    tray_language: "Language",
    tray_exit: "Exit",
    tooltip_connected_prefix: "BTReceiver - Connected: ",
    tooltip_waiting: "BTReceiver - Waiting for device",
    tooltip_idle: "BTReceiver - Idle",
    fallback_device_name: "Bluetooth Device",
};

static VI: Strings = Strings {
    header_devices: "Thiết bị Bluetooth",
    btn_refresh: "Làm mới",
    btn_connect: "Kết nối",
    btn_disconnect: "Ngắt",
    chk_auto_short: "Tự động",
    status_connected: "Đã kết nối âm thanh",
    status_connecting: "Đang kết nối...",
    status_waiting_auto: "Chờ tự động kết nối",
    status_paused: "Tạm ngắt",
    status_disconnected: "Chưa kết nối",
    empty_no_devices: "Chưa có điện thoại ghép đôi trong Windows",
    empty_bt_error: "Bluetooth không khả dụng (cần Windows 10 2004+)",
    volume_muted: "Tắt tiếng",
    opt_auto_reconnect: "Tự động kết nối lại khi mất sóng",
    opt_start_with_windows: "Khởi động ngầm cùng Windows",
    tray_open: "Mở BTReceiver",
    tray_mute_stream: "Tắt tiếng điện thoại",
    tray_reset_audio: "Làm mới luồng âm thanh",
    tray_language: "Ngôn ngữ",
    tray_exit: "Thoát",
    tooltip_connected_prefix: "BTReceiver - Đã kết nối: ",
    tooltip_waiting: "BTReceiver - Tự động chờ kết nối",
    tooltip_idle: "BTReceiver - Chưa kết nối",
    fallback_device_name: "Thiết bị Bluetooth",
};

static JA: Strings = Strings {
    header_devices: "Bluetooth デバイス",
    btn_refresh: "更新",
    btn_connect: "接続",
    btn_disconnect: "切断",
    chk_auto_short: "自動",
    status_connected: "音声接続中",
    status_connecting: "接続しています...",
    status_waiting_auto: "自動接続を待機中",
    status_paused: "一時停止",
    status_disconnected: "未接続",
    empty_no_devices: "ペアリング済みのスマートフォンがありません",
    empty_bt_error: "Bluetooth が利用できません (Windows 10 2004以降が必要)",
    volume_muted: "ミュート",
    opt_auto_reconnect: "範囲内で自動的に再接続する",
    opt_start_with_windows: "Windows 起動時にトレイへ常駐",
    tray_open: "BTReceiver を開く",
    tray_mute_stream: "スマホ音声をミュート",
    tray_reset_audio: "音声ストリームを再初期化",
    tray_language: "言語 (Language)",
    tray_exit: "終了",
    tooltip_connected_prefix: "BTReceiver - 接続中: ",
    tooltip_waiting: "BTReceiver - 自動接続待機中",
    tooltip_idle: "BTReceiver - 待機中",
    fallback_device_name: "Bluetooth デバイス",
};

static KO: Strings = Strings {
    header_devices: "Bluetooth 기기",
    btn_refresh: "새로고침",
    btn_connect: "연결",
    btn_disconnect: "해제",
    chk_auto_short: "자동",
    status_connected: "오디오 연결됨",
    status_connecting: "연결 중...",
    status_waiting_auto: "자동 연결 대기 중",
    status_paused: "일시 중지됨",
    status_disconnected: "연결 안 됨",
    empty_no_devices: "페어링된 휴대폰이 없습니다",
    empty_bt_error: "Bluetooth 사용 불가 (Windows 10 2004 이상 필요)",
    volume_muted: "음소거",
    opt_auto_reconnect: "범위 내 진입 시 자동 재연결",
    opt_start_with_windows: "Windows 시작 시 트레이에서 실행",
    tray_open: "BTReceiver 열기",
    tray_mute_stream: "휴대폰 오디오 음소거",
    tray_reset_audio: "오디오 스트림 재설정",
    tray_language: "언어 (Language)",
    tray_exit: "종료",
    tooltip_connected_prefix: "BTReceiver - 연결됨: ",
    tooltip_waiting: "BTReceiver - 자동 연결 대기 중",
    tooltip_idle: "BTReceiver - 대기 중",
    fallback_device_name: "Bluetooth 기기",
};

static ZH: Strings = Strings {
    header_devices: "蓝牙设备",
    btn_refresh: "刷新",
    btn_connect: "连接",
    btn_disconnect: "断开",
    chk_auto_short: "自动",
    status_connected: "音频已连接",
    status_connecting: "正在连接...",
    status_waiting_auto: "后台等待自动连接",
    status_paused: "已暂停",
    status_disconnected: "未连接",
    empty_no_devices: "未找到已配对的蓝牙手机",
    empty_bt_error: "蓝牙不可用 (需要 Windows 10 2004 或更高版本)",
    volume_muted: "静音",
    opt_auto_reconnect: "进入范围时自动重新连接",
    opt_start_with_windows: "随 Windows 启动并最小化到托盘",
    tray_open: "打开 BTReceiver",
    tray_mute_stream: "手机音频静音",
    tray_reset_audio: "重置音频流",
    tray_language: "语言 (Language)",
    tray_exit: "退出",
    tooltip_connected_prefix: "BTReceiver - 已连接: ",
    tooltip_waiting: "BTReceiver - 等待设备连接",
    tooltip_idle: "BTReceiver - 空闲",
    fallback_device_name: "蓝牙设备",
};

static ES: Strings = Strings {
    header_devices: "Dispositivos Bluetooth",
    btn_refresh: "Actualizar",
    btn_connect: "Conectar",
    btn_disconnect: "Desconectar",
    chk_auto_short: "Auto",
    status_connected: "Audio conectado",
    status_connecting: "Conectando...",
    status_waiting_auto: "Esperando en segundo plano",
    status_paused: "Pausado",
    status_disconnected: "No conectado",
    empty_no_devices: "No hay teléfonos Bluetooth vinculados",
    empty_bt_error: "Bluetooth no disponible (requiere Windows 10 2004+)",
    volume_muted: "Silencio",
    opt_auto_reconnect: "Reconectar automáticamente al acercarse",
    opt_start_with_windows: "Iniciar minimizado con Windows",
    tray_open: "Abrir BTReceiver",
    tray_mute_stream: "Silenciar audio del teléfono",
    tray_reset_audio: "Reiniciar flujo de audio",
    tray_language: "Idioma (Language)",
    tray_exit: "Salir",
    tooltip_connected_prefix: "BTReceiver - Conectado: ",
    tooltip_waiting: "BTReceiver - Esperando dispositivo",
    tooltip_idle: "BTReceiver - Inactivo",
    fallback_device_name: "Dispositivo Bluetooth",
};

static DE: Strings = Strings {
    header_devices: "Bluetooth-Geräte",
    btn_refresh: "Aktualisieren",
    btn_connect: "Verbinden",
    btn_disconnect: "Trennen",
    chk_auto_short: "Auto",
    status_connected: "Audio verbunden",
    status_connecting: "Verbinde...",
    status_waiting_auto: "Warte im Hintergrund",
    status_paused: "Pausiert",
    status_disconnected: "Nicht verbunden",
    empty_no_devices: "Keine gekoppelten Bluetooth-Telefone gefunden",
    empty_bt_error: "Bluetooth nicht verfügbar (Windows 10 2004+ erforderlich)",
    volume_muted: "Stumm",
    opt_auto_reconnect: "Automatisch wiederverbinden in Reichweite",
    opt_start_with_windows: "Minimiert mit Windows starten",
    tray_open: "BTReceiver öffnen",
    tray_mute_stream: "Telefon-Audio stummschalten",
    tray_reset_audio: "Audiostream neu starten",
    tray_language: "Sprache (Language)",
    tray_exit: "Beenden",
    tooltip_connected_prefix: "BTReceiver - Verbunden: ",
    tooltip_waiting: "BTReceiver - Warte auf Gerät",
    tooltip_idle: "BTReceiver - Bereit",
    fallback_device_name: "Bluetooth-Gerät",
};

static FR: Strings = Strings {
    header_devices: "Appareils Bluetooth",
    btn_refresh: "Actualiser",
    btn_connect: "Connecter",
    btn_disconnect: "Déconnecter",
    chk_auto_short: "Auto",
    status_connected: "Audio connecté",
    status_connecting: "Connexion...",
    status_waiting_auto: "En attente en arrière-plan",
    status_paused: "En pause",
    status_disconnected: "Non connecté",
    empty_no_devices: "Aucun téléphone Bluetooth jumelé trouvé",
    empty_bt_error: "Bluetooth indisponible (Windows 10 2004+ requis)",
    volume_muted: "Muet",
    opt_auto_reconnect: "Reconnexion auto à portée",
    opt_start_with_windows: "Démarrer réduit avec Windows",
    tray_open: "Ouvrir BTReceiver",
    tray_mute_stream: "Couper le son du téléphone",
    tray_reset_audio: "Réinitialiser le flux audio",
    tray_language: "Langue (Language)",
    tray_exit: "Quitter",
    tooltip_connected_prefix: "BTReceiver - Connecté : ",
    tooltip_waiting: "BTReceiver - En attente d'appareil",
    tooltip_idle: "BTReceiver - Inactif",
    fallback_device_name: "Appareil Bluetooth",
};
