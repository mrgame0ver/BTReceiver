# Changelog

All notable changes to **BTReceiver** will be documented in this file.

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
