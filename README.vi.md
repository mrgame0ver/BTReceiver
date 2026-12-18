# BTReceiver

<p align="left">
  <img src="https://img.shields.io/badge/N%E1%BB%81n%20t%E1%BA%A3ng-Windows%2010%20(2004%2B)%20%7C%20Windows%2011-0078D4?style=flat-square" alt="Platform"/>
  <img src="https://img.shields.io/badge/Ng%C3%B4n%20ng%E1%BB%AF-Rust-CE422B?style=flat-square" alt="Rust"/>
  <img src="https://img.shields.io/badge/Dung%20l%C6%B0%E1%BB%A3ng-~515%20KB-2EA043?style=flat-square" alt="Binary Size"/>
  <img src="https://img.shields.io/badge/Gi%E1%BA%A5y%20ph%C3%A9p-MIT-6E7681?style=flat-square" alt="License"/>
</p>

**[English](README.md)** | **Tiếng Việt**

**BTReceiver** là tiện ích thu âm thanh Bluetooth (Bluetooth A2DP Sink) siêu nhẹ viết hoàn toàn bằng **Rust** cho Windows 10 và Windows 11. Ứng dụng biến máy tính của bạn thành loa Bluetooth không dây cho điện thoại hoặc máy tính bảng, hoạt động gọn gàng dưới khay hệ thống (System Tray) với khả năng tự động kết nối lại khi vào vùng sóng và tự phục hồi luồng âm thanh WASAPI khi bị kẹt tiếng.

<p align="center">
  <img src="docs/images/how-it-works.svg" alt="Cơ chế hoạt động của BTReceiver" width="880"/>
</p>

---

## Hình ảnh giao diện & hoạt động

### Giao diện gốc Windows (Tự động theo chế độ Tối / Sáng)
Tự động đồng bộ màu theo thiết lập Light / Dark của Windows và hiển thị sắc nét trên màn hình High-DPI (`PerMonitorV2`) — không dùng WebView hay Electron.

<p align="center">
  <img src="docs/images/ui-dark-light.png" alt="Giao diện Dark và Light của BTReceiver" width="880"/>
</p>

### Hoạt động dưới System Tray & Chuyển đổi 8 ngôn ngữ tức thì
Nhấn nút đóng `[X]` hoặc thu nhỏ `[_]` để ẩn gọn ứng dụng xuống khay hệ thống. Nhấp chuột trái vào biểu tượng để ẩn/hiện cửa sổ, hoặc nhấp chuột phải để kết nối nhanh, làm mới luồng âm thanh và chuyển đổi ngôn ngữ ngay lập tức.

<p align="center">
  <img src="docs/images/system-tray-workflow.png" alt="Menu System Tray và chọn ngôn ngữ" width="880"/>
</p>

---

## Tính năng nổi bật

- **Siêu nhẹ & Độc lập (Portable)**: Một file `BTReceiver.exe` duy nhất (~515 KB, tốn ~7.5 MB RAM, `0% CPU` khi chờ). Chỉ gọi thư viện hệ thống có sẵn của Windows, chạy ngay trên mọi máy Windows 10 (2004+) / Windows 11 mà không cần cài thêm runtime ngoài.
- **Tự động kết nối lại thông minh (Dual-Mode Auto-Reconnect)**:
  - Vừa mở sẵn cổng lắng nghe (`StartAsync`) để bạn có thể bấm kết nối trực tiếp từ menu Bluetooth trên điện thoại, vừa chủ động tự bắt lại kết nối (`OpenAsync`) mỗi khi bạn cầm điện thoại quay lại bàn làm việc, khi mới bật máy hoặc khi mở máy từ chế độ Sleep.
  - Tự dừng quét sóng ngầm ngay khi đang phát nhạc để âm thanh mượt tuyệt đối, đồng thời tôn trọng thao tác bấm **Ngắt (Disconnect)** thủ công của bạn trong phiên hiện tại.
- **Nhận diện mất sóng tức thì (`< 0.3 giây`)**: Theo dõi trực tiếp liên kết phần cứng `BluetoothDevice.ConnectionStatusChanged` để cập nhật trạng thái ngay khoảnh khắc điện thoại tắt Bluetooth hoặc ra khỏi vùng phủ sóng.
- **Tự động cứu kẹt âm thanh & Tự chuyển theo Tai nghe/Loa mới (`AudioStreamWatchdog`)**: Khắc phục triệt để lỗi kinh điển của Windows `Audiosrv` (*báo đã kết nối nhưng phát video không lên tiếng*), đồng thời tự động chuyển luồng nhạc điện thoại sang tai nghe hoặc loa mới ngay khi bạn cắm/rút thiết bị âm thanh trên PC.
- **Điều khiển nhạc Bluetooth AVRCP & Phím tắt toàn cục**: Hiển thị tên bài hát/ca sĩ đang phát từ điện thoại, bấm **Qua bài / Tạm dừng** ngay trên cửa sổ, menu System Tray hoặc phím tắt toàn cục (`Ctrl+Alt+Space`, `Ctrl+Alt+Trái/Phải`, `Ctrl+Alt+Lên/Xuống`, `Ctrl+Alt+M`) khi đang làm việc ở ứng dụng khác.
- **Thanh chỉnh âm lượng riêng cho điện thoại (`0–100%`)**: Kéo chuột hoặc lăn con lăn chuột để tăng/giảm/tắt tiếng điện thoại độc lập hoàn toàn với âm lượng game hay phần mềm trên máy tính.
- **Hỗ trợ 8 ngôn ngữ**: Mặc định **English**, chuyển đổi tức thì sang **Tiếng Việt, 日本語, 한국어, 简体中文, Español, Deutsch, Français**.

<p align="center">
  <img src="docs/images/auto-reconnect-watchdog.svg" alt="Cơ chế tự kết nối lại và AudioStreamWatchdog" width="880"/>
</p>

---

## Hướng dẫn sử dụng nhanh

1. Ghép đôi (Pair) điện thoại với máy tính một lần trong **Windows Settings → Bluetooth & devices**.
2. Chạy file `BTReceiver.exe`.
3. Nhấn **Connect (Kết nối)** ở dòng tên điện thoại của bạn — ô **Auto (Tự động)** sẽ tự động được tích chọn và lưu nhớ cho mọi lần sau.
4. *(Khuyên dùng)* Tích chọn **Start minimized with Windows (Khởi động ngầm cùng Windows)** rồi đóng cửa sổ `[X]` để ứng dụng nằm dưới khay hệ thống và tự động phục vụ mỗi ngày.

---

## Biên dịch từ mã nguồn

Yêu cầu cài đặt [Rust](https://rustup.rs/) `1.75+` trên Windows:

```powershell
cargo build --release
```
File thực thi sau khi tối ưu nằm tại `target/release/BTReceiver.exe`.

---

## Giấy phép

Phát hành theo giấy phép mã nguồn mở [MIT License](LICENSE).
