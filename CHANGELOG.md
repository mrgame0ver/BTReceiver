# Changelog

All notable changes to **BTReceiver** will be documented in this file.

## [1.1.0] - 2026-12-18

### Added
- **Bluetooth AVRCP Media Controls & Track Info** (`src/media_control.rs`): Displays currently playing phone track title/artist and provides native geometric Prev / Play-Pause / Next buttons directly in the compact window and System Tray menu (filtering out local PC media apps so only your connected phone is controlled).
- **Optional Global Media Hotkeys** (`WM_HOTKEY`): Control phone playback and stream volume from anywhere in Windows while BTReceiver stays minimized in the System Tray (`Ctrl+Alt+Space` Play/Pause, `Ctrl+Alt+Right/Left` Next/Prev, `Ctrl+Alt+Up/Down` Phone Volume ±5%, `Ctrl+Alt+M` Mute).
- **Independent Phone Stream Volume Slider & Mute**: Adjust phone audio volume (`0–100%`) independently of PC system/game volume via drag slider, mouse wheel over the media panel, or hotkeys (persisted across sessions).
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
