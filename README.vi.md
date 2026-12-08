# ovpn3 GUI

[English](README.md)

<img src="assets/app-icon/openvpn3-gui-128.png" width="64" alt="Biểu tượng ovpn3 GUI">

Ứng dụng desktop Linux nhỏ gọn cho **openvpn3-client**, dùng Qt 6. App hỗ trợ
import profile `.ovpn`, đăng nhập bằng tài khoản hoặc chứng chỉ, nhập OTP,
xem lưu lượng trực tiếp và giữ VPN trong system tray. App quản lý session qua
D-Bus API của OpenVPN 3 và dùng CLI cho một số thao tác profile.
Khi đang rảnh, app tự gắn vào session bật từ bên ngoài (ví dụ
`openvpn3 session-start`) nếu profile đó có trong danh sách của app.

Giao diện hỗ trợ tiếng Anh và tiếng Việt. Dự án **không liên kết với OpenVPN Inc.**
OpenVPN là nhãn hiệu của OpenVPN Inc.

### Yêu cầu

- **Hệ thống:** Ubuntu 24.04 LTS có desktop đồ họa. System tray giúp chạy app ở nền.
- **VPN backend:** `openvpn3-client` từ kho gói OpenVPN dành cho phiên bản Ubuntu đang dùng. Kiểm tra bằng `openvpn3 version`.
- **Thư viện:** Python 3.12+, PyQt6 và Qt SVG, D-Bus, PyGObject, keyring hỗ trợ Secret Service như GNOME Keyring. Gói `.deb` khai báo các phụ thuộc cần thiết.

### Cài từ bản phát hành

Cài `openvpn3-client` theo hướng dẫn Linux của OpenVPN trước. Tải file `.deb`
từ [GitHub Releases](https://github.com/phuocptworks/ovpn3-gui/releases), rồi
chạy trong thư mục chứa file:

```bash
sudo apt install ./openvpn3-gui_1.1.0_all.deb
```

Mở **ovpn3 GUI** trong Activities hoặc chạy `openvpn3-gui`. App chạy bằng tài
khoản desktop hiện tại; không mở bằng sudo.

### Chạy từ mã nguồn

Sau khi cấu hình kho gói OpenVPN, cài phụ thuộc và lấy mã nguồn:

```bash
sudo apt install openvpn3-client python3-pyqt6 python3-pyqt6.qtsvg \
  python3-dbus python3-gi python3-keyring python3-secretstorage \
  libxcb-cursor0 qt6-gtk-platformtheme gnome-keyring
git clone https://github.com/phuocptworks/ovpn3-gui.git
cd ovpn3-gui
OPENVPN3_GUI_QT_BINDING=pyqt6 python3 main.py
```

Cài launcher desktop và lệnh `openvpn3-gui`:

```bash
./install_launcher.sh
```

Đảm bảo `~/.local/bin` nằm trong `PATH` của terminal và phiên desktop trước
khi bật khởi động cùng đăng nhập. Giữ nguyên thư mục mã nguồn sau khi cài
launcher. App cũng hỗ trợ PySide6; bản `.deb` dùng PyQt6.

### Sử dụng

1. Bấm **+ Import**, kéo thả file `.ovpn` vào cửa sổ hoặc nhấn `Ctrl+I`.
2. Chọn profile rồi nhập tài khoản nếu được yêu cầu. Profile chỉ dùng chứng chỉ tự ẩn form mật khẩu; bấm **Nhập tài khoản** để nhập thủ công khi cần.
3. Bấm **Kết nối**. Nếu server yêu cầu OTP hoặc xác thực bổ sung, trả lời trong hộp thoại hiện ra.
4. Bấm **Ngắt kết nối** để dừng VPN. Enter trong ô mật khẩu chỉ thực hiện kết nối.

Đóng cửa sổ để giữ app trong tray. **Thoát** chỉ dừng GUI; session VPN đã kết nối tiếp tục do openvpn3-client quản lý.
Mở lại app để nhận session có sẵn của profile đang chọn. Mở lần thứ hai sẽ
đưa cửa sổ đang chạy lên trước.

Tray đổi màu theo trạng thái: xanh là đã kết nối, vàng là đang kết nối, xám là
chưa kết nối và đỏ là lỗi. Đồ thị hiển thị tốc độ trực tiếp và tổng dung lượng
phiên. **Sao chép** hoặc ☰ → **Sao chép log** (`Ctrl+Shift+C`) che mọi username
đã lưu và username đang nhập bằng `***`, không phân biệt hoa thường; log trên
màn hình vẫn giữ nguyên. Log thô của openvpn3 giữ ngôn ngữ gốc. Hãy kiểm tra
trước khi chia sẻ vì tính năng này chỉ che username đã biết, không che mọi dữ liệu
nhạy cảm có thể có trong log.

Menu ☰ còn hỗ trợ tải lại profile (`Ctrl+R`), quên thông tin đăng nhập, xoá
profile và xem thông tin ứng dụng. Xoá profile cần xác nhận và ngắt session
trước; thông tin đăng nhập cũng bị xoá nhưng file `.ovpn` gốc vẫn còn.
`Ctrl+L` thu gọn log; `Ctrl+Q` thoát app.

### Ngôn ngữ và khởi động khi đăng nhập

Chọn ☰ → **Language / Ngôn ngữ** → **English** hoặc **Tiếng Việt**, rồi khởi
động lại app. Khi chưa lưu lựa chọn, app lấy biến không rỗng đầu tiên trong
`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`: bắt đầu bằng `vi` thì dùng tiếng Việt,
còn lại dùng tiếng Anh. Khóa dịch còn thiếu được lấy từ bản tiếng Anh.

Bật ☰ → **Khởi động khi đăng nhập** để tạo
`$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop`, mặc định là
`~/.config/autostart/openvpn3-gui.desktop`. Bỏ chọn để xoá file đó. Lệnh chạy là
`openvpn3-gui --minimized`: app ẩn cửa sổ khi có tray, còn không thì mở bình
thường. Có thể dùng cờ này thủ công. Tính năng chỉ mở GUI, không tự kết nối VPN.

### Tương thích và bảo mật

**Tự động tương thích profile** mặc định bật. Trước khi kết nối, app có thể đặt
`allow-compression=asym` khi profile chứa `comp-lzo` hoặc `compress`. Chế độ này
cho phép nhận dữ liệu nén từ server mà không nén dữ liệu gửi đi. Hộp thoại nén
còn có `no` và `yes`; chỉ dùng `yes` khi server yêu cầu và đã cân nhắc rủi ro nén.

Thuật toán mã hoá cũ, chứng chỉ cũ và TLS 1.0 cần anh/chị chủ động bật
☰ → **Cho phép hạ bảo mật khi tương thích**, mặc định tắt. Nếu chưa cho phép,
app chỉ ghi log và hiện override cần thiết. App thử lại tự động tối đa hai lần.
Override được lưu vào profile OpenVPN; tắt tự động tương thích không xoá các
override đã đặt. Khi thử lại profile dùng OTP, cần mã mới. Nên ưu tiên nâng cấp
cấu hình bảo mật của server.

### Vị trí lưu mật khẩu và cấu hình

| Dữ liệu | Vị trí |
|---|---|
| Username, profile cuối, ngôn ngữ, lựa chọn tương thích | `$XDG_CONFIG_HOME/openvpn3-gui/config.json`, mặc định `~/.config/openvpn3-gui/config.json`; quyền 0600 |
| Mật khẩu | Keyring hệ thống, service `openvpn3-gui`, phân biệt theo tên profile |
| Profile VPN đã import và override | Do openvpn3-client quản lý |
| Khởi động khi đăng nhập | `$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop` |

**Lưu Username và Password** chỉ lưu mật khẩu khi keyring khả dụng; thiếu
keyring thì chỉ nhớ username. Mật khẩu plaintext của bản cũ được chuyển sang
keyring nếu có thể. Khi chuyển đổi thất bại, app giữ dữ liệu cũ và cảnh báo
profile liên quan. Dùng menu xoá thông tin đăng nhập để xoá mục trong cấu hình
app và keyring.

Gỡ gói vẫn giữ cấu hình, keyring và file autostart của người dùng. Nếu đã bật
khởi động khi đăng nhập, hãy tắt trước khi gỡ:

```bash
sudo apt remove openvpn3-gui
```

### Xử lý sự cố

| Hiện tượng | Kiểm tra hoặc cách xử lý |
|---|---|
| `Compression Error` sau khi kết nối | Xem log, trạng thái tự động tương thích và yêu cầu nén của server. Đặt tay bằng `openvpn3 config-manage --config PROFILE --allow-compression asym`. |
| Profile chạy với OpenVPN 2.x nhưng không có trong app | Import file `.ovpn` vào openvpn3; hai chương trình không dùng chung kho profile đã import. |
| Qt không nạp được plugin `xcb` | Cài hoặc cài lại `libxcb-cursor0`. |
| Hộp thoại chọn file khác giao diện desktop | Cài `qt6-gtk-platformtheme` trên GNOME. |
| Không nhớ mật khẩu | Kiểm tra GNOME Keyring hoặc backend Secret Service khác đang chạy và đã mở khoá; đăng xuất rồi đăng nhập lại sau khi cài. |
| Danh sách profile trống | Chạy `openvpn3 configs-list`, `openvpn3 version` và xem output khi mở `openvpn3-gui` từ terminal. |
| Không tự mở khi đăng nhập | Kiểm tra file autostart, lệnh `openvpn3-gui` trong `PATH` của desktop và khả năng hỗ trợ autostart của desktop. |

Hạn chế hiện tại: app không tự phát hiện session được mở từ nơi khác sau khi
GUI đã chạy. Mở lại app để nhận session của profile đang chọn.

### Dành cho người bảo trì

Phần [Maintainers trong README tiếng Anh](README.md#maintainers) mô tả cấu trúc
mã nguồn, hợp đồng i18n, lệnh kiểm thử và những điểm cần lưu ý. Phiên bản lấy từ
`APP_VERSION` trong `main.py`. Đóng gói bằng `./packaging/build-deb.sh`; kết quả
ở `dist/openvpn3-gui_<version>_all.deb`.

### Giấy phép và ghi công

- **Ứng dụng:** [MIT](LICENSE), Copyright (c) 2026 phuocptworks.
- **Font Inter:** SIL Open Font License 1.1, xem `assets/fonts/Inter-LICENSE.txt`.
- **Feather Icons:** MIT, dùng cho menu, help, eye, cloud, download và upload.
- **Biểu tượng app:** Thiết kế riêng cho ovpn3 GUI.

Dự án độc lập này không liên kết với OpenVPN Inc.
