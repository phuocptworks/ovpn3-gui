# ovpn3 GUI

<img src="assets/app-icon/openvpn3-gui-128.png" width="64" alt="ovpn3 GUI icon">

A small desktop GUI for **openvpn3** on Linux (Ubuntu 24.04, GNOME). It talks to
`openvpn3-client` through its D-Bus API: import `.ovpn` profiles, connect with
username/password and OTP, see live traffic, and keep the VPN in the system tray.
Passwords are stored only in the system keyring. The UI is currently in Vietnamese.

GUI cho **openvpn3** trên Linux. App giao tiếp với `openvpn3-client` qua D-Bus API,
không gọi lệnh CLI để kết nối.

Đây **không phải** sản phẩm của OpenVPN Inc. OpenVPN là nhãn hiệu của OpenVPN Inc.

---

## Cài đặt

### Yêu cầu

- Ubuntu 24.04 LTS (amd64)
- `openvpn3-client` từ apt repo chính thức của OpenVPN

### Bước 1 — cài openvpn3-client

Bỏ qua bước này nếu máy đã có `openvpn3`. Script kiểm tra trước, đã có thì
nó chỉ báo rồi thoát, chạy lại nhiều lần không sao.

```bash
sudo ./setup-openvpn3-repo.sh
```

### Bước 2 — cài app

```bash
sudo apt install ./openvpn3-gui_1.3.0_all.deb
```

`apt` sẽ tự kéo về các thư viện cần thiết. Nếu nó báo thiếu `openvpn3-client`
thì nghĩa là bước 1 chưa chạy.

### Bước 3 — mở app

Tìm **ovpn3 GUI** trong Activities, hoặc chạy `openvpn3-gui` ở terminal.

---

## Sử dụng

1. Bấm **+ Import** (hoặc kéo thả file `.ovpn` thẳng vào cửa sổ, hoặc `Ctrl+I`)
2. Chọn profile trong danh sách, nhập Username / Password (profile cert-only tự bỏ qua bước nhập mật khẩu)
3. Bấm **Connect**

Tick **Lưu Username và Password** thì mật khẩu được ghi vào keyring hệ thống
(gnome-keyring), không phải file text. Không có keyring thì app chỉ nhớ username.

Nếu server bật xác thực 2 lớp, một hộp thoại nhập mã sẽ hiện trong lúc kết nối.

Bấm dấu **X** để thu app xuống system tray, VPN vẫn chạy. Muốn thoát hẳn thì
dùng menu ☰ → **Thoát**, hoặc chuột phải icon tray → **Thoát**.

Icon tray đổi màu theo trạng thái: xanh = đã kết nối, vàng = đang kết nối,
xám = chưa kết nối, đỏ = lỗi.

### Menu ☰

| Mục | Tác dụng |
|---|---|
| Import profile (.ovpn)... | Nạp file profile mới |
| Tải lại danh sách profile | Quét lại các profile đã import |
| Xoá thông tin đăng nhập đã lưu | Xoá username/mật khẩu của profile đang chọn, giữ lại profile |
| **Xoá profile này...** | Xoá hẳn profile khỏi openvpn3 |
| **Tự động tương thích profile** | Bật/tắt việc app tự sửa cấu hình cho profile cũ. Mặc định **BẬT** |
| Chế độ nén cho profile này... | Đặt tay `allow-compression` = no / asym / yes |
| Sao chép log | Copy toàn bộ log ra clipboard |
| Về ứng dụng | Số phiên bản, binding Qt đang dùng |
| Thoát | Đóng hẳn app (VPN vẫn tiếp tục chạy) |

**Xoá profile** có xác nhận trước, mặc định là No. Nó xoá luôn thông tin đăng
nhập đã lưu, nhưng **không** xoá file `.ovpn` gốc trên máy — muốn dùng lại thì
Import lại là được. Không xoá được profile đang có session VPN: app sẽ báo và
yêu cầu Disconnect trước.

---

## Tự động tương thích profile cũ

Nhiều server OpenVPN 2.x còn dùng cấu hình cũ mà OpenVPN 3 chặn
theo mặc định. Triệu chứng kinh điển: nhập đúng mật khẩu, log báo `Connected:`
rồi **ngay giây đó** rơi ra với dòng
`Compression Error: server pushed compression settings that are not allowed`.

App **tự xử lý lỗi nén**. Trước khi mở session nó đọc nội dung profile,
thấy `comp-lzo` / `compress` là tự đặt `allow-compression=asym`.

Nếu vẫn fail vì lý do làm **hạ mức bảo mật** (thuật toán cũ, certificate chuẩn
cũ, TLS 1.0), app **không tự sửa** mà ghi rõ trong log và banner cần override
nào. Chỉ khi anh/chị bật menu ☰ → **Cho phép hạ bảo mật khi tương thích**
(mặc định **TẮT**) thì app mới tự đặt override đó và kết nối lại, tối đa 2 lần.
Override được lưu vào profile trong openvpn3.

Sau khi sửa, app hiện thông báo tray + một dòng banner nói rõ đã bật gì. Không
có dialog nào chặn giữa đường.

Vì sao sửa **trước** chứ không phải sau khi lỗi: profile có OTP mà retry sau
khi fail thì phải gõ OTP lần thứ hai.

`asym` nghĩa là chỉ **nhận** dữ liệu nén từ server, client không tự nén. Cách
này vẫn bịt lỗ hổng VORACLE (tấn công đó cần chính client nén dữ liệu của nó),
nên an toàn hơn `yes`.

Muốn tắt: menu ☰ → bỏ tick **Tự động tương thích profile**. Lựa chọn được ghi
vào `settings.auto_compat` trong file cấu hình.

---

## Những điều nên biết

**Thoát app không ngắt VPN.** Session do `openvpn3-client` quản lý ở tầng hệ
thống, không phụ thuộc app. Đóng app xong VPN vẫn chạy; mở app lại nó tự nhận
lại session đang chạy và tiếp tục hiển thị đúng thời gian kết nối.

**App không cần sudo.** openvpn3 chạy service riêng dưới user hệ thống
`_openvpn`, D-Bus cho phép mọi user local gọi. Chỉ cần sudo hai lần lúc cài:
cài `openvpn3-client` và cài file `.deb`.

**Chỉ mở được một cửa sổ.** Bấm launcher lần thứ hai sẽ đưa cửa sổ đang mở lên
trước, không mở thêm app mới.

**Enter trong ô mật khẩu chỉ để kết nối.** Không bao giờ ngắt kết nối. Muốn
ngắt phải bấm nút Disconnect.

**Log là log gốc của openvpn3**, không phải app tự sinh, nên dán log đi hỏi ai
cũng đọc được.

**Hạn chế đã biết:** app chỉ dò session đang chạy lúc khởi động. Nếu VPN được
bật từ chỗ khác (`openvpn3 session-start` ở terminal) trong lúc app đang mở,
app sẽ không nhận ra và vẫn hiện Disconnected. Đóng mở lại app là xong.

---

## Mật khẩu được lưu ở đâu

| Dữ liệu | Vị trí |
|---|---|
| Username, profile chọn lần cuối, `auto_compat` | `~/.config/openvpn3-gui/config.json` (quyền 0600) |
| Mật khẩu | Keyring hệ thống, service `openvpn3-gui` |

Xoá thông tin đăng nhập đã lưu: menu ☰ → **Xoá thông tin đăng nhập đã lưu**.

Gỡ app bằng `apt remove` **không** xoá hai thứ trên, để cài lại không mất
thông tin. Muốn xoá sạch thì tự xoá thư mục config và mục keyring.

---

## Xử lý sự cố

**Kết nối được vài giây rồi rơi, log có `Compression Error`**

Nghĩa là tính năng tự tương thích đang bị tắt. Bật lại ở menu ☰, hoặc sửa tay:

```bash
openvpn3 config-manage --config <tên-profile> --allow-compression asym
```

**Profile chạy được bằng `sudo openvpn --config x.ovpn` nhưng app không thấy**

Máy có hai chương trình khác nhau: `openvpn` 2.x (`/usr/sbin/openvpn`, cần
sudo) và `openvpn3` (app dùng cái này). Profile chạy bằng lệnh trên là **chưa
từng được import vào openvpn3**. Cách chữa: Import nó vào app.

**App không mở, terminal báo lỗi Qt platform plugin "xcb"**

```bash
sudo apt install --reinstall libxcb-cursor0
```

**Hộp thoại chọn file trông cũ kiểu Windows XP**

Thiếu platformtheme của GTK:

```bash
sudo apt install qt6-gtk-platformtheme
```

**Không lưu được mật khẩu, app báo keyring không dùng được**

gnome-keyring chưa chạy hoặc chưa mở khoá:

```bash
sudo apt install gnome-keyring
```

Đăng xuất rồi đăng nhập lại.

**Danh sách profile trống dù đã import**

Kiểm tra `openvpn3-client` có hoạt động:

```bash
openvpn3 configs-list
openvpn3 version
```

**Xem log chi tiết**

Chạy từ terminal để thấy thông báo lỗi:

```bash
openvpn3-gui
```

---

## Gỡ cài đặt

```bash
sudo apt remove openvpn3-gui
```

---

## Dành cho người bảo trì

### Đóng gói lại

Số phiên bản lấy từ `APP_VERSION` trong `main.py` — **sửa một chỗ đó là đủ**.

```bash
./packaging/build-deb.sh                   # dùng APP_VERSION trong main.py
VERSION=1.3.0 ./packaging/build-deb.sh     # ghi đè khi cần
```

Kết quả ở `dist/openvpn3-gui_<version>_all.deb`.

### Cấu trúc mã nguồn

| File | Vai trò |
|---|---|
| `qt_compat.py` | Lớp tương thích Qt6 — PySide6 hoặc PyQt6. Mọi module khác chỉ import từ đây |
| `secret_store.py` | Bọc keyring hệ thống |
| `config_store.py` | Cấu hình JSON, tự migrate mật khẩu plaintext của bản cũ sang keyring |
| `openvpn_wrapper.py` | D-Bus API, worker thread (connect / disconnect / monitor), pre-flight + reactive compat |
| `ui_widgets.py` | Widget vẽ tay: đồ thị traffic, card, icon trạng thái |
| `main.py` | Cửa sổ chính, tray, signal bridge, dialog 2FA, chặn nhiều instance. Giữ `APP_VERSION` |

Ghim binding Qt khi cần thử: `OPENVPN3_GUI_QT_BINDING=pyqt6` hoặc `pyside6`.

### Những cái bẫy đã gặp, đừng lặp lại

1. **`LD_LIBRARY_PATH` gán trong Python là vô nghĩa.** Dynamic loader chỉ đọc
   biến này lúc process khởi động. Muốn có tác dụng phải `os.execv()` lại
   process. Nếu không, plugin xcb của Qt6 fail và app âm thầm rơi xuống Qt5.
2. **QSS không có selector thì cascade xuống mọi widget con.** Đặt
   `background-color` trần trên container làm mọi `QLabel` con vẽ nền đó, tạo
   các ô chữ nhật lệch màu. Luôn dùng `#objectName { ... }`.
3. **Ký tự `&` trong text Qt là mnemonic**, hiện thành gạch chân chữ kế tiếp.
   Dùng `&&` hoặc tránh hẳn.
4. **Sau `ProvideInput()` phải `Ready()` rồi mới `Connect()`.** Gọi `Connect()`
   khi session chưa Ready thì lệnh bị bỏ qua im lặng, session treo tới hết
   timeout rồi rơi vào `AUTH_FAILED`.
5. **Enum `LogCategory` của openvpn3 xếp tăng dần** (`DEBUG=1 … INFO=4,
   WARN=5, ERROR=6`). Map ngược sẽ gắn nhãn `[WARN]` cho mọi dòng info.
6. **Sửa override phải làm trước khi mở session**, không phải sau khi fail —
   nếu không, profile có OTP bắt user gõ OTP hai lần.
7. **`returnPressed` ở ô mật khẩu không được nối vào hàm toggle
   connect/disconnect** — cửa sổ giành focus rồi user bấm Enter là ngắt VPN
   đang chạy.

---

## Giấy phép

- Mã nguồn: [MIT](LICENSE), Copyright (c) 2026 phuocptworks.
- Font Inter (`assets/fonts/`): SIL Open Font License 1.1.
- Icon menu, help, eye, cloud, download, upload (`assets/*.svg`): Feather Icons, MIT.
