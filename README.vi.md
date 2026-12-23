# ovpn3-gui

[English](README.md)

<img src="assets/app-icon/openvpn3-gui-128.png" width="64" alt="Biểu tượng ovpn3-gui">

`ovpn3-gui` là ứng dụng desktop Linux không chính thức cho `openvpn3-client`, được viết bằng Rust và Tauri 2. Ứng dụng quản lý profile `.ovpn`, kết nối nhiều VPN cùng lúc, xác thực OTP, lưu mật khẩu trong Keyring hệ thống, hiển thị biểu đồ lưu lượng trực tiếp và chạy trên khay hệ thống qua D-Bus API của OpenVPN 3.

<p>
  <img src="assets/screenshots/main-list.png" width="360" alt="VPN đang hoạt động và danh sách profile (dữ liệu mẫu)">
  <img src="assets/screenshots/otp-prompt.png" width="360" alt="Hộp thoại nhập mã OTP (dữ liệu mẫu)">
</p>

## Yêu cầu

- **Nền tảng đã kiểm thử:** Ubuntu 24.04 LTS, GNOME trên X11, kiến trúc `amd64`.
- **Chưa kiểm thử:** Phiên Wayland, các môi trường desktop ngoài GNOME, các bản phân phối Linux khác và kiến trúc ngoài `amd64` như `arm64`.
- **VPN backend:** `openvpn3-client` từ kho gói Linux của OpenVPN. Bạn có thể kiểm tra bằng lệnh `openvpn3 version`.
- **Gói phụ thuộc khi chạy:** Gói `.deb` yêu cầu `openvpn3-client`, `libayatana-appindicator3-1`, `xdg-desktop-portal`, GTK 3 và WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`). Gói khuyến nghị cài `xdg-desktop-portal-gnome` (hoặc `xdg-desktop-portal-gtk`) và `gnome-keyring` (hoặc dịch vụ Secret Service tương đương).

## Cài đặt

Bạn cần cài `openvpn3-client` trước theo hướng dẫn Linux của OpenVPN. Tải tệp `openvpn3-gui_<version>_amd64.deb` từ [GitHub Releases](https://github.com/phuocptworks/ovpn3-gui/releases), rồi cài từ thư mục chứa tệp:

```bash
sudo apt install ./openvpn3-gui_<version>_amd64.deb
```

Mở **ovpn3-gui** từ Activities hoặc chạy lệnh `openvpn3-gui` bằng tài khoản desktop hiện tại. Không chạy ứng dụng với `sudo`.

## Nâng cấp từ 1.x

Sau khi nâng cấp, bản 1.x vẫn chạy trong khay hệ thống. Bạn hãy chọn **Thoát** ở bản cũ một lần rồi mở lại `ovpn3-gui`. Thoát bản 1.x sẽ ngắt VPN do chính bản 1.x kết nối, nên hãy xong việc cần VPN đó trước. Từ bản 2.0, **Thoát** giữ nguyên các VPN đã kết nối.

Cấu hình `config.json` và mật khẩu trong Keyring từ bản 1.x được giữ nguyên. Nếu tệp `config.json` cũ còn mật khẩu chưa mã hóa, `ovpn3-gui` sẽ chuyển mật khẩu đó sang Keyring và xóa khỏi `config.json` ở lần kết nối tiếp theo khi Keyring đang mở khóa.

## Sử dụng

### Kết nối lần đầu

1. Vào **Quản lý profile**, bấm **Thêm** (hoặc nhấn `Ctrl+I`), hoặc kéo tệp `.ovpn` vào cửa sổ.
2. Kiểm tra phần xem trước máy chủ và giao thức, nhập tên hiển thị rồi xác nhận. Tệp `.ovpn` tham chiếu tệp bên ngoài (tách riêng `ca`, `cert`, `key` hoặc `tls-auth`) không nhập được qua D-Bus; hãy dùng tệp `.ovpn` đã nhúng sẵn chứng chỉ và khóa.
3. Bấm **Kết nối** cạnh profile muốn dùng.
4. Nếu máy chủ yêu cầu đăng nhập, nhập **Tên đăng nhập** và **Mật khẩu**. Chọn **Ghi nhớ đăng nhập** nếu bạn muốn lưu vào Keyring.
5. Bấm **Ngắt** để dừng VPN.

### Kết nối nhiều VPN cùng lúc

Khi có một VPN đang hoạt động, màn hình chính hiển thị biểu đồ lưu lượng 60 giây, tốc độ tải xuống và tải lên, tổng dung lượng phiên, thời gian kết nối, máy chủ và giao thức. Bấm **Kết nối thêm VPN** để mở danh sách profile và bật thêm kết nối khác.

Khi có từ hai VPN đang hoạt động trở lên, cửa sổ chuyển sang dạng danh sách kèm biểu đồ thu gọn và nút **Ngắt** riêng cho từng VPN.

### Máy chủ có dùng nén

OpenVPN 3 mặc định chặn nén, nên profile có dòng `comp-lzo` hoặc `compress` có thể đăng nhập xong rồi bị ngắt. Khi bạn bấm **Kết nối**, app đặt `allow-compression=asym` cho profile đó trước khi kết nối và báo một lần.

- **Cho phép gì:** máy chủ được gửi dữ liệu nén. App không bao giờ nén dữ liệu bạn gửi đi.
- **Rủi ro còn lại:** kích thước dữ liệu nén trả về có thể làm lộ thông tin của lưu lượng không mã hóa bên trong VPN, ví dụ trang HTTP thường.
- **Khi nào app không đặt:** profile đã có cài đặt `allow-compression`, có dòng `allow-compression no`, đã bị khóa, hoặc thuộc người dùng khác.
- **Profile không có hai dòng trên:** app không biết trước máy chủ có dùng nén. Nếu đăng nhập đúng mà kết nối vẫn thất bại, hãy tìm `Compression Error` trong [nhật ký OpenVPN 3](#xử-lý-sự-cố), rồi chạy `openvpn3 config-manage --config TÊN --allow-compression asym`.
- **Muốn cấm hẳn:** chạy `openvpn3 config-manage --config TÊN --allow-compression no`. Chỉ gỡ cài đặt bằng `--unset-override` thì chưa đủ, vì app sẽ đặt lại ở lần kết nối sau.

### Mã OTP và xác thực trình duyệt

Khi máy chủ yêu cầu mã OTP, hộp thoại **Nhập mã xác thực** hiện ra với 6 ô. Nếu mã dài hơn 6 ký tự, bấm **Mã dài hơn 6 ký tự** hoặc dán trực tiếp toàn bộ mã. Số 0 ở đầu mã được giữ nguyên.

Khi máy chủ yêu cầu đăng nhập qua trình duyệt, `ovpn3-gui` chỉ chấp nhận liên kết HTTPS và chỉ mở trình duyệt khi bạn bấm **Mở trang xác thực**.

### Mật khẩu đã lưu

Mật khẩu được lưu trong Keyring hệ thống dưới service `openvpn3-gui` theo tên profile. `ovpn3-gui` không ghi mật khẩu vào `config.json`.

- **Thời điểm lưu:** Khi bạn chọn **Ghi nhớ đăng nhập** lúc kết nối, mật khẩu chỉ được ghi vào Keyring sau khi VPN đạt trạng thái **Đã kết nối**.
- **Sửa hoặc xóa thông tin đăng nhập:** Vào **Quản lý profile**, chọn profile rồi bấm **Sửa** (hoặc **Nhập**) ở dòng **Đăng nhập**. Để trống ô mật khẩu nếu bạn chỉ muốn đổi tên đăng nhập mà giữ nguyên mật khẩu cũ. Bấm **Quên** để xóa cả tên đăng nhập và mật khẩu đã lưu. Sau khi bị từ chối ở bước OTP, bạn cũng có thể bấm **Đổi mật khẩu đã lưu** ngay trong hộp thoại OTP.
- **Khi nào tự động điền dừng lại:**
  - Nếu không dùng OTP, chỉ cần một lần bị từ chối là tự động điền dừng lại; lần bấm sau sẽ mở màn **Đăng nhập** với tên đăng nhập điền sẵn.
  - Nếu có dùng OTP, tự động điền dừng lại sau hai lần bị từ chối liên tiếp khi chưa từng kết nối thành công.
  - Khi bạn bấm **Quên**, hoặc khi profile bị xóa bên ngoài ứng dụng rồi nhập lại cùng tên, ứng dụng sẽ không tự gửi mật khẩu cũ cho tới khi bạn xác nhận hoặc nhập lại.
  - Mật khẩu khóa riêng, tài khoản Proxy và mã PIN PKCS#11 không bao giờ được tự điền bằng mật khẩu VPN và không lưu vào Keyring.

### Khay hệ thống, đóng cửa sổ và thoát

Biểu tượng khay hệ thống có màu xanh khi có ít nhất một VPN đang kết nối và màu xám khi chưa có. Menu khay gồm **Mở ovpn3-gui**, danh sách phiên đang có cùng trạng thái và mục **Thoát**.

- **Đóng cửa sổ:** Khi bật **Thu nhỏ xuống tray khi đóng** và desktop có khay hệ thống, đóng cửa sổ sẽ ẩn ứng dụng xuống khay. Nếu không có khay hoặc bạn tắt tùy chọn này, đóng cửa sổ chỉ thu nhỏ xuống thanh tác vụ để tránh mất cửa sổ. Các ô mật khẩu đang mở sẽ tự xóa khi cửa sổ ẩn đi.
- **Thoát:** Chọn **Thoát** (`Ctrl+Q`, menu ứng dụng hoặc menu khay) sẽ dừng GUI và giữ nguyên các VPN đã kết nối do `openvpn3-client` quản lý. Khi mở lại `ovpn3-gui`, ứng dụng tự nhận lại các phiên đó. Nếu có kết nối đang chờ đăng nhập hoặc OTP, **Thoát** sẽ hỏi xác nhận và chỉ hủy lượt đang chờ.
- **Một tiến trình duy nhất:** Mở `ovpn3-gui` lần thứ hai sẽ đưa cửa sổ đang chạy lên trước.

### Cài đặt

Mở menu ứng dụng và chọn **Cài đặt**. Có đúng bốn mục:

- **Chủ đề:** **Theo hệ thống**, **Nền tối** hoặc **Nền sáng**. Chủ đề hệ thống được đọc qua Settings Portal của desktop.
- **Ngôn ngữ:** `Tiếng Việt` hoặc `English`. Thay đổi có hiệu lực ngay trên cả cửa sổ chính và cửa sổ **Nhật ký**.
- **Khởi động khi đăng nhập:** Tạo hoặc xóa tệp `$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop` chạy lệnh `/usr/bin/openvpn3-gui --minimized`. Tùy chọn này chỉ mở GUI ở chế độ ẩn khi có khay, không tự kết nối VPN.
- **Thu nhỏ xuống tray khi đóng:** Mặc định bật.

### Phím tắt

| Cửa sổ | Phím tắt | Chức năng |
|---|---|---|
| Chính | `Ctrl+I` | Thêm profile (nhập tệp `.ovpn`) |
| Chính | `Ctrl+R` | Tải lại danh sách profile và phiên đang chạy |
| Chính | `Ctrl+Q` | Thoát `ovpn3-gui` |
| Chính | `Esc` | Quay lại từ màn hình phụ hoặc đóng hộp thoại |
| Chính | `Tab` | Di chuyển tiêu điểm giữa các nút và ô nhập |
| Nhật ký | `Ctrl+A` | Chọn tất cả mục đang hiển thị theo bộ lọc |
| Nhật ký | `Ctrl+C` | Sao chép các mục đã chọn |
| Nhật ký | `Click`, `Ctrl+Click`, `Shift+Click` | Chọn một mục, nhiều mục hoặc một dải mục |
| Nhật ký | `Esc` | Đóng menu chuột phải hoặc hộp thoại |

### Nhật ký

Bấm **Nhật ký** để mở cửa sổ nhật ký riêng. Cửa sổ này chỉ ghi các sự kiện trạng thái có cấu trúc (đã kết nối, đã kết thúc, đang chờ xác thực, đang kết nối lại, bị từ chối quyền, sự kiện chưa rõ), tối đa 200 mục mỗi phiên và 1.000 mục trong bộ nhớ. Log thô của OpenVPN, mật khẩu và mã OTP không bao giờ được ghi lại.

Tùy chọn **Ẩn thông tin nhạy cảm** mặc định bật. Khi bật, tên profile được đổi thành nhãn ẩn danh (`VPN 1`, `VPN 2`, ...), còn tên tài khoản, địa chỉ email, thiết bị `tunN`, tên máy chủ và địa chỉ IPv4/IPv6 được che thành `[đã ẩn]`. Bấm **Xem trước** để kiểm tra chính xác nội dung mà nút **Sao chép** sẽ đưa vào clipboard.

## Xử lý sự cố

| Hiện tượng | Nguyên nhân và cách xử lý |
|---|---|
| Thông báo desktop báo "Bản ovpn3-gui cũ vẫn đang chạy" | Bản 1.x vẫn đang chạy ở khay hệ thống và giữ socket kích hoạt. Hãy chọn **Thoát** ở cửa sổ bản 1.x một lần rồi mở lại `ovpn3-gui`. Lưu ý rằng thoát bản 1.x sẽ ngắt VPN do chính nó kết nối. |
| VPN thứ hai đứng ở **Đang kết nối...** và báo **Lâu chưa kết nối được** | Sau 15 giây, ứng dụng cảnh báo kết nối chậm. Nếu VPN đang bật dùng chung máy chủ, cảnh báo hiện sau 5 giây và nêu tên VPN đó. VPN đang bật trước đó có thể đổi DNS hoặc bảng định tuyến khiến máy chủ của VPN thứ hai không tới được. `ovpn3-gui` không tự đổi DNS hay route; hãy ngắt VPN kia trước rồi kết nối lại. |
| **Kết nối thất bại** mà không có lý do | OpenVPN 3 đóng phiên lỗi ngay lập tức nên app thường không đọc được lý do. Chạy `journalctl --since "10 min ago" \| grep openvpn3` rồi xem các dòng cuối trước `Stopping VPN client`. |
| **VPN đã bị ngắt** | VPN đang bật thì bị đóng, dù bạn không bấm **Ngắt** trong app. Máy chủ, mạng hoặc công cụ khác như `openvpn3 session-manage` đều có thể gây ra. Bấm **Kết nối** để bật lại. |
| **Cài đặt nén chưa phù hợp** | OpenVPN 3 dừng kết nối vì cài đặt nén. Mở chi tiết profile để xem app có tự sửa được không, và đọc mục [Máy chủ có dùng nén](#máy-chủ-có-dùng-nén). |
| **Sai mật khẩu hoặc mã OTP** | OpenVPN 3 không phân biệt sai mật khẩu với sai hoặc hết hạn mã OTP. Hãy chờ mã mới rồi thử lại. Nếu bạn vừa đổi mật khẩu, bấm **Đổi mật khẩu đã lưu** trong hộp thoại OTP hoặc cập nhật trong **Quản lý profile**. Sau hai lần bị từ chối liên tiếp, tự động điền sẽ dừng và yêu cầu nhập lại mật khẩu. |
| **Keyring đang khóa** hoặc **Chưa lưu được mật khẩu** | Mở khóa Keyring đăng nhập (ví dụ GNOME Keyring), rồi bấm **Thử lưu lại** hoặc kết nối lại. Nếu chưa muốn mở khóa ngay, bấm **Dùng một lần**; VPN vẫn giữ kết nối. |
| Báo "Không kết nối được OpenVPN 3" hoặc "OpenVPN 3 hoặc dịch vụ hệ thống chưa sẵn sàng" | Kiểm tra gói `openvpn3-client` đã cài và dịch vụ D-Bus có phản hồi hay không bằng lệnh `openvpn3 version` và `openvpn3 configs-list`. |
| Không thấy biểu tượng khay trên GNOME | GNOME cần tiện ích mở rộng AppIndicator (như `gnome-shell-extension-appindicator` / Ubuntu AppIndicators) để hiện biểu tượng khay. Khi không có khay, đóng cửa sổ sẽ thu nhỏ ứng dụng xuống thanh tác vụ thay vì ẩn mất. |

## Vị trí cấu hình và gỡ cài đặt

| Dữ liệu | Vị trí |
|---|---|
| Cài đặt, tên đăng nhập, mục yêu thích, trạng thái mật khẩu đã lưu | `$XDG_CONFIG_HOME/openvpn3-gui/config.json` (mặc định `~/.config/openvpn3-gui/config.json`, quyền `0600`) |
| Mật khẩu đã lưu | Keyring hệ thống, service `openvpn3-gui`, phân biệt theo tên profile |
| Profile VPN đã nhập | Do `openvpn3-client` quản lý |
| Tệp khởi động cùng đăng nhập | `$XDG_CONFIG_HOME/autostart/openvpn3-gui.desktop` |
| Bộ nhớ đệm WebView | `$XDG_CACHE_HOME/openvpn3-gui/webview` |
| Khóa tiến trình và socket | `$XDG_RUNTIME_DIR/openvpn3-gui/` |

Để gỡ gói:

```bash
sudo apt remove openvpn3-gui
```

Gỡ gói chỉ xóa tệp thực thi, tệp `.desktop` và biểu tượng của ứng dụng. Các mục còn lại trên máy gồm `~/.config/openvpn3-gui/`, mật khẩu trong Keyring dưới service `openvpn3-gui`, profile đã nhập trong `openvpn3-client`, `~/.cache/openvpn3-gui/` và `~/.config/autostart/openvpn3-gui.desktop`. Nếu đã bật **Khởi động khi đăng nhập**, bạn hãy tắt trước khi gỡ gói.

## Build và kiểm thử từ mã nguồn

Workspace Rust/Tauri của bản 2.x nằm trong thư mục `rust/` (`ovpn3-core`, `ovpn3-dbus` và `ovpn3-desktop`). Bạn cần bộ công cụ Rust và Node.js (cho bộ test giao diện).

Trên Ubuntu 24.04, bạn có thể cài các gói phát triển GTK 3, WebKitGTK 4.1 và AppIndicator, hoặc tải sysroot cô lập mà không cần `sudo`:

```bash
git clone https://github.com/phuocptworks/ovpn3-gui.git
cd ovpn3-gui/rust
./packaging/fetch-sysroot.sh
```

Build tệp thực thi bản phát hành hoặc đóng gói `.deb`:

```bash
./packaging/build.sh --release --features desktop,tauri/custom-protocol
./packaging/build-deb.sh
```

`build-deb.sh` tạo gói tại `rust/target/package/openvpn3-gui_<version>_amd64.deb` và kiểm tra bằng `desktop-file-validate`, `dpkg-deb` và `lintian`.

Chạy kiểm tra mã nguồn và kiểm thử (không cần sysroot):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --no-default-features --all-targets --locked --offline -- -D warnings
cargo test --workspace --no-default-features --locked --offline
node --test crates/ovpn3-desktop/ui/tests/ui.test.mjs
```

Xem [rust/packaging/README.md](rust/packaging/README.md) để biết thứ tự tìm sysroot và các cờ cho nhà phát triển (`--readonly`, `--data-root`, `--fixture`).

Các tệp Python/PyQt6 của bản 1.x ở thư mục gốc vẫn nằm trong kho mã nguồn như lịch sử của bản 1.x.

## Giấy phép

- **Ứng dụng:** [Giấy phép MIT](LICENSE), Copyright (c) 2026 phuocptworks.
- **Font Inter:** SIL Open Font License 1.1; xem [assets/fonts/Inter-LICENSE.txt](assets/fonts/Inter-LICENSE.txt).
- **Feather Icons:** Giấy phép MIT.

Đây là dự án độc lập, không liên kết và không được OpenVPN Inc. bảo trợ. OpenVPN là nhãn hiệu của OpenVPN Inc.
