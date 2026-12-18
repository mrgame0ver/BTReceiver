# Changelog

All notable changes to **BTReceiver** will be documented in this file.

## [1.2.0] - 2026-12-18

### Added
- **In-App Direct GitHub Self-Updater** (`src/updater.rs`): Check, download, PE-verify (`x64` / `ARM64` CPU header validation), and hot-replace the running `BTReceiver.exe` directly from GitHub Releases via native Windows `WinHTTP` — zero external installer or heavy HTTP runtime required.

## [1.1.1] - 2026-12-18

### Changed & Fixed
- **Zero-Latency Lock-Free Phone Volume Slider**: Re-architected the phone stream volume bar using `AtomicU32` + event coalescing (`controls_dirty`) and cached `ISimpleAudioVolume` COM pointers (`0ms` UI drag response, eliminating message-queue lag).
- **Streamlined Native UI**: Removed incompatible Windows AVRCP media transport controls and global hotkeys for maximum reliability across all smartphones while retaining independent phone volume/mute and automatic default output device switching.

## [1.1.0] - 2026-12-18

### Added
- **Independent Phone Stream Volume Slider & Mute**: Adjust or mute your phone's audio stream (`0–100%`) independently of PC system/game volume via drag slider or mouse wheel (persisted across sessions).
- **Automatic Default Audio Output Switching**: Detects when you plug/unplug headphones, USB DACs, or switch default Windows playback devices and automatically migrates/rebinds the Bluetooth audio stream to the new output device.

## [1.0.0] - 2026-12-17

### Added
- Native Windows 10 (2004+) / Windows 11 Bluetooth A2DP Audio Receiver (`Windows.Media.Audio.AudioPlaybackConnection`) written in pure Rust.
- Compact, native Win32 GDI interface (~515 KB standalone `.exe`, ~7.5 MB RAM, 0% idle CPU) with automatic Windows System Light / Dark theme synchronization and `PerMonitorV2` High-DPI scaling.
- Full System Tray integration (`Shell_NotifyIconW`) with dynamic active-audio badge, live tooltip, `TaskbarCreated` Explorer-restart recovery, and 1-click device connect/disconnect context menu.
- Dual-mode Smart Auto-Reconnect (`StartAsync` passive incoming listener + adaptive `OpenAsync` background reconnect on boot, wake from Sleep/Hibernate, and return to Bluetooth range).
- Real-time `BluetoothDevice` hardware ACL link monitor (`ConnectionStatusChanged`) for sub-second (`< 0.3s`) disconnect and return-to-range detection.
- Self-healing `AudioStreamWatchdog` monitoring WASAPI `%b{guid}` loopback sessions, KS bridge jack streaming state (`IKsJackDescription`), and `IAudioMeterInformation` peak levels to automatically recover stalled silent Windows A2DP capture streams in-place.
- Built-in 8-language localization (**English** default, plus **Tiếng Việt, 日本語, 한국어, 简体中文, Español, Deutsch, Français**).
- Self-healing `Start minimized with Windows` Registry startup option (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\BTReceiver`).
- Automated GitHub Actions CI/CD workflow for `x64` and `ARM64` Windows release builds.
