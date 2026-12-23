# Lớp headless M2b — đang triển khai

`dto.rs` định nghĩa metadata IPC. Không chuyển `Config`, `Profile` lưu trữ hoặc `SecretString` trực tiếp vào DTO. `ApiError` chỉ nhận mã phân loại; constructor và deserializer lọc `details` theo allowlist directive, và bỏ mọi detail khi mã khác `ExternalFileRefs`.

`fixture.rs` cung cấp chín preset qua `Fixture::preset`, bao gồm `creating_attempt`, hoặc đọc JSON qua `Fixture::load`. JSON có ba khóa `snapshot`, `telemetry`, `logs` theo các DTO tương ứng; mọi thay đổi sau khi đọc chỉ nằm trong bộ nhớ. Mỗi phiên có 60 mẫu cách nhau một giây, với mẫu `None` tại vị trí 30 để kiểm tra ngắt nét. CLI nhận `--fixture <preset_or_json>` và bỏ instance lock, ép Mock Keyring và WebView tạm, từ chối kết hợp probe. Shell chưa cung cấp handlers để frontend dùng fixture.

`service.rs` chứa `AppService`, `ServiceState` và hai backend. Constructor live gọi bootstrap metadata một lần; helper `remove_then_cleanup` chỉ chạm Keyring/favorite sau khi Remove thành công. `terminate_coordinator` dùng effect từ Coordinator thật và chính sách timeout của lifecycle. `wait_for_sigterm` đăng ký signal khi được await, nhưng shell chưa spawn future này. `request_quit(false)` hủy creating attempts và giữ phiên đã kết nối; interactive Live hiện luôn yêu cầu xác nhận, chưa phân loại pending attempts.

`EventSink` nhận metadata sau khi service nhả khóa. Get snapshot/telemetry và cancel mới hỗ trợ Fixture; Live trả `Unavailable`. `sample_fixture_telemetry(ts_ms)` nhận đồng hồ từ test, giữ 60 mẫu mới nhất; chưa phải sampler live chạy mỗi giây. `set_main_visible(false)` ngừng push, `true` phát toàn bộ cửa sổ telemetry. Ba test mới không thay thế gate capability split hoặc kiểm chứng SIGTERM qua shell thật.

Kiểm chứng từ thư mục `rust`:

```sh
cargo test -p ovpn3-desktop --test m2b --no-default-features --locked --offline
cargo clippy --workspace --no-default-features --all-targets --locked --offline -- -D warnings
./packaging/build.sh --features desktop,tauri/custom-protocol
```

Các test hiện có xác nhận helper và fixture; không chứng minh toàn bộ gate M2b. ACL, handlers, tray, watchers, auth live và frozen IPC contract vẫn cần triển khai trước M3. Tham chiếu báo cáo `rust-tauri-plan/reports/T-M2b.md` trong thư mục artifact của dự án để xem output thực tế.

### T-M2b-4a — IPC và shell

Shell đã thay các handler spike bằng 25 command trong `commands.rs`, đăng ký AppService qua manage và chuyển event metadata qua TauriEventSink. `tray.rs` cấp sẵn năm slot và cập nhật tại chỗ; lỗi khởi tạo tray đặt `tray_available=false` trong fixture. Main đóng bằng hide/minimize theo lifecycle, logs có kích thước nhớ trong phiên, SIGTERM gọi graceful quit.

ACL main có 22 command, logs có ba command log và listen/unlisten. `pick_ovpn_file` gọi `ovpn3_dbus::portal::open_ovpn_file_chooser` trên session bus qua XDG Portal, trả null khi hủy; không cần plugin dialog. Fixture không mở URI hoặc ghi autostart thật. Các mô tả “shell chưa” ở phần ghi nhận trước đã được thay thế bởi mục này; live watchers, mapping snapshot và mutations chưa có vẫn thuộc T-M2b-4b. Interactive quit live vẫn giữ hành vi yêu cầu xác nhận hiện có vì Coordinator chưa công bố danh sách attempt cho shell.

Hợp đồng frozen cho M3 nằm tại `rust-tauri-plan/ipc-contract.md` trong artifact dự án. Chạy test capability để đối chiếu chính xác tập lệnh build manifest với ACL.

### T-M2b-4b — checkpoint Portal và theme

`TauriEventSink` chuyển `theme_or_lang_changed` đến cả `main` và `logs` nếu cửa sổ tồn tại. Payload giữ nguyên `SettingsDto`; các cập nhật system theme Live chưa được nối vào service.

Test Portal-only kiểm tra lời gọi Portal và quét các tệp Rust trong `src/`; test `t_m2b_theme_targets_open_windows` kiểm tra routing tại shell. Đây là kiểm tra mã nguồn, chưa phải kiểm thử Portal hoặc WebView tích hợp. Live discovery, mutations/auth, watchers/sampler và sửa interactive quit vẫn chưa hoàn tất; checkpoint này không xác nhận M2b live-ready.
