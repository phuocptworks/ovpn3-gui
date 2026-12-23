### Mục đích và kiến trúc

Adapter async `zbus 6.8`/Tokio cho OpenVPN 3 Linux v27.2, XDG Portal và login1. `OpenVpnBus::system()` dùng system bus; `from_connection()` nhận connection bất kỳ để kiểm thử cô lập.

| Tệp | Trách nhiệm |
|---|---|
| `client.rs` | Proxy không cache thuộc tính, discovery backoff 100/150/200/250 ms, owner watch và epoch |
| `error.rs` | Chuyển `MethodError` và `FDO` thành mã lỗi không chứa phản hồi thô |
| `config_mgr.rs` | Discovery, metadata, fetch ACL-safe, kiểm tên trùng, import và remove theo path |
| `session_mgr.rs` | Snapshot, tạo tunnel, queue-empty → Ready → Connect, Disconnect và signal stream |
| `auth_queue.rs` | Đọc mọi group trong round và cung cấp secret tới unique owner đã xác minh |
| `portal.rs` | FileChooser, URI tệp cục bộ, chủ đề hệ thống và mở HTTPS đã validate |
| `system_watch.rs` | Tray watcher, Wake và Lock của login1 session hiện tại |

### Hợp đồng tích hợp

- **Epoch:** Service giữ `EpochWatch` suốt vòng đời connection và đọc `state`; thả watch sẽ hủy task. Mất config owner chỉ đặt `config_owner=None`; không kích hoạt dịch vụ. Thay connection phải cấp `bus` generation mới.
- **Discovery:** Chỉ read-only config mới retry `UnknownMethod`, `UnknownObject`, `ServiceUnknown`, tối đa 5 lần. Mọi mutation chỉ gửi một lần; `Unknown` cần reconcile ở service, không tự phát lại.
- **Snapshot:** `ProfileKey` gồm UID/path/import timestamp. `SessionRef.session_created` là Unix seconds. Snapshot session giữ `config_path` đọc được kể cả khi thuộc tính khác bị Denied; nếu chính path bị ACL chặn thì để `None`, caller không được tự gán profile.
- **Auth:** Core `AuthHandle` chưa có slot coordinates nên adapter dùng `SlotHandle` bọc handle cùng type/group/id. Service phải giữ binding nonce-slot ở phía Rust; không nhận binding do frontend tự khai. `current_owner_fn` phải đọc owner hiện tại; `validate_fn` phải gọi `AuthFlow::take_handle` trong cùng lượt đồng bộ để kiểm round/nonce/deadline/cancel và tiêu thụ handle. Không dùng callback luôn trả `true` trong sản phẩm.
- **Secret:** `provide_slot` nhận `SecretString` bằng move, xác minh unique name, gọi trực tiếp unique owner rồi drop secret ngay khi lời gọi kết thúc. Core zeroize chuỗi nguồn; buffer serialization nội bộ của zbus không có cam kết zeroize từ adapter.
- **Coordinator:** Service chỉ thực thi `ready_and_connect` theo effect được fence của core, một lần mỗi round. Adapter tự chặn khi bất kỳ group input nào chưa rỗng. Cancel và Disconnect đều gọi `disconnect` theo session path; quyết định được hủy phiên nào thuộc Coordinator.
- **System:** Khi nhận Wake, service phải reset telemetry và refetch sessions/devices/statistics. Lock yêu cầu service xóa secret đang hiển thị; adapter không quản lý GUI. `GetSessionByPID` không tìm được login session sẽ trả lỗi để service xử lý rõ ràng.
- **Portal:** Đăng ký Response tại request path suy ra từ unique bus name và UUID trước OpenFile. Chỉ chấp nhận local `file://`, không NUL/query/fragment; kết quả `None` là người dùng hủy. OpenURI nhận duy nhất `ValidatedWebUrl`; service chỉ gọi khi có thao tác người dùng.
- **Signal:** Các helper session/manager trả `MessageStream`, caller giải mã `(u32,u32,String)` hoặc `(OwnedObjectPath,u16,u32)` và kiểm epoch/session trước khi áp dụng. Không đăng ký log forwarding.

### Kiểm thử

```sh
cd rust
cargo test -p ovpn3-dbus --locked --offline
cargo clippy -p ovpn3-dbus --all-targets --locked --offline -- -D warnings
cargo check --workspace --no-default-features --locked --offline
```

`tests/contract.rs` đọc cả bốn XML capture và so chữ ký interface/method/signal/property đang dùng. `tests/replay.rs` tạo `dbus-daemon --session --nofork --address=unix:path=<tempdir>/bus`, dùng toàn bộ connection riêng, không dựa vào bus thật hay thay biến môi trường.

Replay lấy slot/description/hidden từ transcript `CAPTURED`; giá trị secret chỉ là dữ liệu giả. API import sản phẩm dùng `false,true` theo contract U-18; capture gốc dùng `true,false` để cô lập dữ liệu thật. Mock replay có khác biệt có chủ đích này và không tái tạo thời gian thực của capture.

### Giới hạn đã biết

`CHALLENGE_DYNAMIC`, `CHALLENGE_AUTH_PENDING`, `OPEN_URL` là **UNVERIFIED** về hợp đồng OpenVPN live; chỉ phân loại slot và kiểm tra transport Portal bằng mock. Không suy ra quy tắc Ready/Connect cho round chưa capture.

Sandbox Worker hiện cấm bind socket Unix (`Operation not permitted`): integration tests vẫn fail rõ ràng, không skip, cần Coordinator chạy ngoài sandbox. Báo cáo gate và output nằm trong `reports/T-M1b.md` của task artifacts. Không coi M1b đã nghiệm thu cho tới khi private-bus suite pass.
