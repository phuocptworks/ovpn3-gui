### Build M0

Chạy `./packaging/build.sh --features desktop,tauri/custom-protocol` từ `rust/`. Script chọn sysroot theo `OVPN3_SYSROOT`, `build-sysroot`, cache riêng, rồi cache `quota-widget-build` chỉ đọc; symlink tạm được dọn khi thoát. Mọi lệnh Cargo build đều dùng `--locked --offline -j 2`.

`fetch-sysroot.sh` chỉ dành cho Ubuntu 24.04 có mạng. Gói dev ghim phiên bản từ metadata APT Noble tại máy chuẩn; script tải bằng `apt-get download` rồi giải nén bằng `dpkg-deb -x`, không dùng sudo và không cài gói. Khi phiên bản ghim biến mất khỏi mirror, cần rà lại danh sách trước khi cập nhật; script không tự thay bằng bản mới.

### Chạy spike an toàn

`target/debug/openvpn3-gui --data-root /tmp/ovpn3-m0-probe --readonly --probe` chỉ gọi FetchAvailableSessions, SearchItems (oo7 low-level API feature `unstable`, không mở session/unlock/đọc secret), NameHasOwner. `--spike-check` bổ sung Portal; chỉ chọn Hủy trong hộp chọn tệp.

Giao diện: `DISPLAY=:1 target/debug/openvpn3-gui --dev-instance /tmp/ovpn3-m0 --readonly`. `--hidden` và `--minimized` ẩn cửa sổ ban đầu; `-name <arg>` bị bỏ qua với cảnh báo. Không có data-root thì bắt buộc readonly và WebView dùng thư mục tạm có vòng đời bằng tiến trình. Đây là shell M0, chưa có single-instance, backend VPN mutation hay lưu log; `log_clear` trả READONLY khi bật cờ bảo vệ.

Mục tray đầu mở cửa sổ; status tĩnh đổi text/enabled mỗi giây trong 60 giây. Nút nhật ký mở/đóng cửa sổ riêng. Cửa sổ `logs` chỉ có quyền core:event và đọc/xóa log, không có quyền Portal hay quản lý cửa sổ. UI có input và dialog để thử composition và Esc, khôi phục focus khi đóng.

### Kiểm tra

`cargo test --workspace --no-default-features --locked --offline` và `cargo clippy --workspace --no-default-features --all-targets --locked --offline -- -D warnings` không cần sysroot. Các dependency dành cho milestone sau được giữ trong manifest/lockfile; lint Cargo unused_dependencies tạm cho phép tại ba stub crate. Bỏ ngoại lệ này khi triển khai các crate đầy đủ.

Kiểm tra live trên X11: Portal mở/hủy; giữ menu tray mở 60 giây; resize ngang/dọc; mở/đóng logs; gõ IBus trong input và dialog, thử Esc khi composition; `xprop WM_CLASS` (cả hai giá trị); `ps -o rss= -p <PID>`. Lặp với `GDK_SCALE=2`, text scale 1.25 và `WEBKIT_DISABLE_DMABUF_RENDERER=1` trong môi trường desktop được phép, đồng thời xác minh dữ liệu WebView chỉ nằm dưới data-root. Không sửa thiết lập GNOME chung từ sandbox.
