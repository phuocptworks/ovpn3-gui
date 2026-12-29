### ovpn3-gui Rust

Workspace gồm `ovpn3-core` (quy tắc thuần, không I/O), `ovpn3-dbus` (gọi OpenVPN 3 qua D-Bus) và `ovpn3-desktop` (dịch vụ, Keyring, tray, giao diện Tauri).

Hướng dẫn build, CLI, kiểm tra và giới hạn nằm trong [packaging/README.md](packaging/README.md). Thư mục `ui/` thuộc `crates/ovpn3-desktop`, dùng HTML/JS nội bộ qua CSP; `build.rs` chỉ tạo ACL Tauri khi bật feature desktop.

Lockfile ghim bộ Tauri theo mẫu local đã dùng trong quota-pulse: Tauri 2.11.5, runtime 2.11.3, runtime-wry 2.11.4, build/macros/codegen 2.6.3, utils 2.9.3. Cặp runtime 2.12.x do resolver chọn ban đầu không khớp API Tauri 2.11.6; utils mới còn gây lỗi macro menu. Không cập nhật riêng từng thành phần mà chưa chạy lại desktop gate.

### Lý do lỗi và gợi ý kết nối

`ovpn3-dbus/src/session_mgr.rs` phân loại thông điệp compression bằng phép khớp chính xác thành `FailureReason`; chỉ giá trị enum đi ra khỏi adapter. `service.rs` giữ `compression_blocked` trong bộ nhớ với cùng vòng đời của `connect_failed`; UI hiển thị lý do ở dòng profile và giải thích trong chi tiết bằng VI/EN. `compression_blocked` cho biết lần bấm tiếp theo có thể sửa; `compression_locked` yêu cầu hỏi quản trị viên VPN.

UI đối chiếu `ProfileDto.server` qua `config_path`: hai profile khác nhau có host đã biết trùng nhau (không phân biệt hoa thường), một phiên connected/reconnecting và một phiên connecting, sẽ hiện gợi ý sau 5 giây. Trường hợp khác giữ 15 giây; tên profile được gán bằng text và bộ đếm chỉ kích hoạt render khi vượt ngưỡng. Không đổi DNS hoặc route.

Kiểm tra hồi quy: `node --test crates/ovpn3-desktop/ui/tests/ui.test.mjs`, `CARGO_TARGET_DIR=/tmp/ovpn3-test-target cargo test --workspace --no-default-features --locked --offline`. Tất cả kiểm tra D-Bus dùng mock/private bus; chưa xác minh trên VPN thật.

Preflight nén chạy sau khi chấp nhận lượt bấm và nhả khóa, trước `NewTunnel`: quét toàn văn profile bằng `ovpn3-core/src/compression.rs`, bỏ inline blocks/comments, độc lập metadata parser. Chỉ đặt `allow-compression=asym` khi có chỉ thị nén legacy hoặc dấu lỗi nén từ lượt do app tạo trước đó; không ghi đè override có sẵn, tôn trọng `allow-compression no`, owner, readonly và `settings.auto_compat=false`. Adapter chỉ cung cấp phương thức ghi dành riêng cho nén. Preflight giới hạn 5 giây; mọi lỗi vẫn đi tới đúng một NewTunnel, không tự thử lại. Cancel tiếp tục qua fence hiện có như lúc NewTunnel đang chờ.

### Phiên biến mất và lỗi D-Bus

- **OpenVPN 3 gỡ phiên ngay khi lỗi.** Từ v27.2, session manager đóng phiên khi nhận `CONN_FAILED`, `CONN_DONE`, `CFG_ERROR` hoặc `PROC_KILLED`, nên app gần như không đọc được `Failed` và lý do nén. Vì vậy `refresh_live_inner` kết luận từ việc phiên biến mất.
- **Phân biệt đã mất với đọc sót.** Danh sách thiếu một phiên do app tạo thì app hỏi thẳng `session_created` của object. `NotFound` hoặc giá trị khác là đã mất. Cùng giá trị thì giữ phiên và form đăng nhập. Lỗi khác thì đánh dấu chưa xác minh.
- **Mã lỗi.** Chưa từng kết nối thì `connect_failed`, đã kết nối thì `connection_dropped`. Không đặt mã khi người dùng đã bấm Ngắt, Hủy, Thoát, khi phiên không do app tạo, hoặc khi session manager đổi chủ. `password_not_saved` báo mật khẩu có tích ghi nhớ nhưng chưa được ghi.
- **Object không còn.** Daemon thật trả `UnknownMethod`, không phải `UnknownObject`; `error.rs` coi cả hai là `NotFound`. Ở hai đường dẫn gốc chúng nghĩa là dịch vụ chưa sẵn sàng. Mock trong `m4b.rs` làm đúng như daemon, giữ nguyên khi thêm test.
- **Thời gian chờ.** Lệnh đổi trạng thái có giới hạn 10 giây; Provide và đọc thuộc tính phiên có giới hạn 2 giây. Luồng gửi đăng nhập, tự điền và dọn phiên nhả khóa khi chờ lệnh phiên; snapshot, Hủy và Thoát vẫn hoạt động. Ngắt/Hủy do người dùng bấm vẫn giữ khóa state tối đa 10 giây khi chờ Disconnect. Lệnh hết giờ có kết quả chưa rõ: chỉ đọc lại trạng thái, không tự gửi lại. Lỗi đọc danh sách profile được thử lại sau ít nhất 5 giây. Không bọc giới hạn quanh cả lượt đọc, vì phần sau có bước lưu Keyring không được hủy giữa chừng.
- **Sự kiện.** `state_changed` chỉ gửi khi nội dung đổi; khi cửa sổ ẩn, thay đổi riêng byte/rate không phát sự kiện. Hiện cửa sổ luôn gửi snapshot đầy đủ. Lỗi nhập thiếu của form giữ theo session/round cho đến khi người dùng nhập hoặc gửi lại. Giao diện không được dựa vào nhịp gửi mỗi giây.

### Thông báo nén

Banner info `compression_notices` mang path/name, tồn tại trong bộ nhớ qua refresh và đóng riêng theo profile ở UI. Không thay đổi OTP counters hoặc saved_suspect do lỗi nén. Kiểm tra bổ sung: unit scanner, mock bus thứ tự SetOverride/NewTunnel và các điều kiện bỏ qua/lỗi, DOM harness VI/EN và đóng banner.

### Trạng thái phiên và form xác thực

Màn Quản lý profile và Chi tiết lấy nhãn từ `sessionStatusKey(session)` theo `phase`, không suy từ việc phiên có `device_name` hay không. Form đăng nhập, passphrase và xác thực web tự mở khi đang ở màn chính, Quản lý hoặc Chi tiết (`AUTH_AUTO_OPEN_SUBVIEWS`). Các màn đang nhập dở như Thêm profile, Sửa đăng nhập, Cài đặt thì không bị chuyển. Người dùng đã bấm quay lại thì form không tự mở lại trong cùng round; nút Xác thực ở Chi tiết và màn chính mở lại form. Passphrase của private key không được lưu vào Keyring.

### Nhãn số lượng trong giao diện

`ui/js/i18n.js` trong `crates/ovpn3-desktop/` giữ hai bộ khóa VI/EN giống nhau. `t()` chọn biến thể trong `SINGULAR_MESSAGES` của ngôn ngữ hiện tại khi `params.count === 1` (riêng `logStatusSummary` dùng `params.total === 1`); các số lượng khác dùng chuỗi gốc. Sáu nhãn UI tiếng Anh có biến thể số ít; nhãn số phiên trên tray cũng dùng số ít ở một. Tiếng Việt giữ nguyên. Hàm thuần `session_count_label()` trong `src/tray.rs` có unit test EN/VI cho 0, 1 và 2 phiên. Kiểm tra bằng `node --test crates/ovpn3-desktop/ui/tests/ui.test.mjs`.
