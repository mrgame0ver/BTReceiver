# BTReceiver

<p align="left">
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20(2004%2B)%20%7C%20Windows%2011-0078D4?style=flat-square" alt="Platform"/>
  <img src="https://img.shields.io/badge/Language-Rust-CE422B?style=flat-square" alt="Rust"/>
  <img src="https://img.shields.io/badge/Binary%20Size-~515%20KB-2EA043?style=flat-square" alt="Binary Size"/>
  <img src="https://img.shields.io/badge/License-MIT-6E7681?style=flat-square" alt="License"/>
</p>

**English** | **[Tiếng Việt](README.vi.md)**

**BTReceiver** is an ultra-lightweight, native Windows Bluetooth Audio Receiver (A2DP Sink) written in pure Rust. It turns your Windows 10 / Windows 11 PC into a wireless Bluetooth speaker for your smartphone or tablet, running quietly in the Windows System Tray with instant disconnect detection, automatic background reconnection, and self-healing WASAPI stream recovery.

<p align="center">
  <img src="docs/images/how-it-works.svg" alt="How BTReceiver Works" width="880"/>
</p>

---

## Screenshots

### Native Windows Dark & Light Theme UI
Automatically matches your Windows `AppsUseLightTheme` setting with crisp `PerMonitorV2` High-DPI rendering — no WebView, Electron, or heavy UWP container.

<p align="center">
  <img src="docs/images/ui-dark-light.png" alt="BTReceiver Dark and Light Theme UI" width="880"/>
</p>

### System Tray Workflow & Instant 8-Language Switcher
Minimize or close `[X]` the window to keep **BTReceiver** running silently in the System Tray. Left-click to toggle the compact window, or right-click to connect/disconnect devices, refresh the audio stream, and switch languages on the fly.

<p align="center">
  <img src="docs/images/system-tray-workflow.png" alt="BTReceiver System Tray and Context Menu" width="880"/>
</p>

---

## Key Features

- **Standalone & Ultra-Lightweight**: Single portable `BTReceiver.exe` (~515 KB, ~7.5 MB private RAM, 0% CPU when idle). Links only against built-in Windows OS libraries — zero external DLLs or Visual C++ Redistributable installers needed.
- **Dual-Mode Smart Auto-Reconnect**:
  - Passively registers the A2DP Sink endpoint (`StartAsync`) so your phone can initiate playback straight from its own Bluetooth settings at any time.
  - Actively reconnects (`OpenAsync`) when your phone walks back into Bluetooth range, on PC startup, or upon waking from Sleep/Hibernate (`WM_POWERBROADCAST`).
  - Pauses background radio paging while audio is connected so playback never stutters, and respects manual **Disconnect** clicks for the current session.
- **Sub-Second Disconnect Detection (`BtLinkMonitor`)**: Subscribes directly to `BluetoothDevice.ConnectionStatusChanged` at the hardware ACL layer to detect Bluetooth power-off or range loss in `< 0.3s`, avoiding the 30-second stale "Connected" delay common in standard `AudioPlaybackConnection` apps.
- **Self-Healing `AudioStreamWatchdog`**: Automatically solves the notorious Windows `Audiosrv` / `BthA2dp.sys` *"connected, but no sound"* bug without requiring app restarts, and **automatically follows Windows Default Audio Output changes** when you plug/unplug headphones or switch speakers.
- **Independent Phone Volume Slider (`0–100%`)**: Lock-free, zero-latency volume control (`ISimpleAudioVolume`) lets you adjust or mute your phone's audio stream independently of PC apps and games via drag slider or mouse wheel.
- **1-Click In-App GitHub Self-Updater**: Built-in `WinHTTP` updater checks GitHub Releases, validates CPU architecture PE signatures (`x64` / `ARM64`), and updates the running `.exe` in-place from the System Tray menu or header badge.
- **8 Built-in Languages**: Defaults to **English**, with instant live switching for **English, Tiếng Việt, 日本語, 한국어, 简体中文, Español, Deutsch, and Français**.

<p align="center">
  <img src="docs/images/auto-reconnect-watchdog.svg" alt="Auto-Reconnect and Self-Healing AudioStreamWatchdog" width="880"/>
</p>

---

## System Requirements

- **Operating System**: Windows 10 version 2004 (Build 19041) or newer, or Windows 11 (`x64` / `ARM64`).
- **Hardware**: Bluetooth adapter with Windows A2DP Sink support.
- **One-Time Setup**: Pair your smartphone or tablet once in **Windows Settings → Bluetooth & devices**.

---

## Quick Start

1. Pair your phone with your Windows PC via **Windows Settings → Bluetooth & devices**.
2. Download and run `BTReceiver.exe` from **Releases** (or build from source below).
3. Click **Connect** next to your phone. **BTReceiver** automatically checks **Auto** for that device so it reconnects automatically whenever you return to your desk.
4. *(Optional)* Check **Start minimized with Windows** and close `[X]` the window to let it run permanently in the System Tray.

### Command-Line Arguments

| Argument | Description |
| --- | --- |
| `--tray`, `--minimized`, `-m` | Launch hidden directly into the Windows System Tray |

### Configuration Storage

User preferences (selected language, auto-reconnect toggle, and remembered Bluetooth device IDs) are stored at:
```text
%APPDATA%\BTReceiver\config.json
```

---

## Building from Source

### Prerequisites
- [Rust](https://rustup.rs/) `1.75` or newer on Windows (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`, or `x86_64-pc-windows-gnullvm`).

### Build Release Executable
```powershell
git clone https://github.com/mrgame0ver/BTReceiver.git
cd BTReceiver
cargo build --release
```
The compiled standalone executable will be located at `target/release/BTReceiver.exe`.

---

## Project Structure

```text
BTReceiver/
├── assets/
│   ├── BTReceiver.ico          # Multi-resolution application icon
│   ├── app.manifest            # Windows 10/11 compatibility & PerMonitorV2 DPI manifest
│   └── app.rc                  # Win32 VersionInfo & embedded resource script
├── docs/images/                # Architecture diagrams & UI screenshots
├── src/
│   ├── main.rs                 # Win32 GDI compact window & independent phone volume bar
│   ├── bluetooth.rs            # WinRT AudioPlaybackConnection, ACL monitor & auto-reconnect
│   ├── audio_watchdog.rs       # WASAPI/KS silence recovery, stream volume & output switcher
│   ├── tray.rs                 # System Tray icon & localized context menus
│   ├── updater.rs              # Native WinHTTP GitHub Releases checker & atomic self-updater
│   ├── icon.rs                 # Procedural runtime tray status icon renderer
│   ├── i18n.rs                 # 8-language translation table (English default)
│   └── config.rs               # JSON persistence & self-healing Windows startup registry
├── build.rs                    # Cross-toolchain Win32 resource compiler (MSVC & GNU/LLVM)
└── Cargo.toml
```

---

## License

Released under the [MIT License](LICENSE).
