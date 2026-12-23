### Miền trạng thái ovpn3-core

Crate thuần Rust nhận snapshot, epoch, thời gian đơn điệu và nonce từ adapter. Core không gọi GUI, D-Bus, Keyring, filesystem, đồng hồ hay nguồn ngẫu nhiên hệ điều hành.

- **model/enums:** ID cấu hình gồm UID/path/import timestamp; ID phiên gồm path/session_created. Các enum wire giữ mã chưa biết và phân loại slot theo đúng OpenVPN 3 v27.2.
- **coordinator:** cấp effect có Fence, xử lý NewTunnel hoàn tất, Cancel, Disconnect, vòng auth và quit. Adapter phải thực thi mỗi effect đúng một lần; StartRound nghĩa là Ready rồi Connect một lần, dừng khi Ready thất bại hoặc còn yêu cầu nhập. Chỉ gọi start_round sau khi toàn bộ slot của vòng đã hoàn tất và vòng mới được xác minh.
- **auth:** mỗi phiên giữ nhóm slot của cả vòng, handle dùng một lần, deadline và owner. Adapter gọi take_handle ngay trước từng UserInputProvide và cung cấp nonce không trùng. Khi đổi owner, hủy AuthFlow cũ; khi ẩn/khóa cửa sổ, hủy secret đang nhập. PendingSave được move ra đúng một lần sau Connected; adapter mới thực hiện ghi Keyring.
- **credential metadata:** adapter giữ SavedCredentialMeta theo ProfileKey/credential_version và lưu saved_suspect sau auto-submit thất bại. Chỉ xóa cờ khi đăng nhập thành công hoặc lưu credential mới thành công; không khởi tạo lại metadata theo attempt.
- **telemetry:** thời gian tính bằng giây đơn điệu, tốc độ byte/giây; mẫu dưới 0,45 giây tích lũy từ baseline trước. Coordinator::metrics lọc epoch/session trước khi nhận số liệu; ended xóa buffer, on_wake yêu cầu refetch; reconnect/wake tạo Gap.
- **event_log:** chỉ enum allowlist; không nhận raw message. Dùng cùng export cho preview và clipboard. Timestamp tùy chọn là giá trị có nghĩa do adapter cung cấp; không suy từ monotonic clock.
- **ovpn_meta:** tối đa 1 MiB đầu vào UTF-8, metadata trong 256 KiB đầu; vẫn kiểm tra tham chiếu ngoài trên toàn tệp. Đây là bộ đọc metadata và guard import; daemon tiếp tục chịu trách nhiệm xác thực đầy đủ cú pháp OpenVPN.

Luồng CHALLENGE_DYNAMIC, CHALLENGE_AUTH_PENDING và OPEN_URL: **UNVERIFIED** về thứ tự sự kiện wire cho tới capture M1b. Core kiểm chứng quy tắc vòng độc lập, chưa chứng minh tương thích daemon thật.

### Kiểm tra

Chạy từ thư mục rust:

```sh
cargo test -p ovpn3-core --locked --offline
cargo clippy -p ovpn3-core --all-targets --locked --offline -- -D warnings
cargo check --workspace --no-default-features --locked --offline
```

12 ID T-M1A bắt buộc được ghi cạnh test tương ứng trong tests/behavior.rs; test bổ sung kiểm tra lifecycle, retry được xác nhận, save, bảng wire chính xác và retention. Không cần bus, VPN thật hay dữ liệu HOME thật.
