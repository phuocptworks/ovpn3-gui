### Storage và vòng đời headless

`config_store` đọc JSON tương thích Python, giữ khóa mở rộng và mật khẩu cũ. `update` khóa file, đọc lại dữ liệu mới nhất rồi ghi nguyên tử; caller không giữ snapshot cũ để ghi đè thay đổi đồng thời. `notices` cung cấp cảnh báo plaintext không kèm tên profile.

`keyring` có real, namespace và mock. `has_saved_item` dùng API SearchItems không mở session; bootstrap nhận Config trong bộ nhớ và chỉ nên chạy lúc khởi động. Caller lưu snapshot bootstrap vào lần ghi hợp lệ tiếp theo. `save_connected` nhận PendingSave từ AuthFlow sau Connected; `forget` chỉ đổi saved khi xóa hết. Backend thật dùng default alias có sẵn, không tạo collection.

`instance` phải acquire trước config, Keyring và D-Bus. Giữ Instance sống suốt tiến trình; caller phục vụ primary activation bằng accept_activation, nhận token để tích hợp desktop activation. Legacy listener được bind nhưng caller vẫn cần xử lý giao thức show.

`lifecycle::request_quit` chỉ nhận danh sách creating đã được coordinator lọc; closure cancel không được thêm established session vào danh sách. CloseDecision và autostart trả kết quả để UI xử lý; chưa nối vòng đời Tauri/SIGTERM tại milestone headless.

Kiểm chứng: `cargo test -p ovpn3-desktop --no-default-features --locked --offline`, `cargo clippy -p ovpn3-desktop --no-default-features --all-targets --locked --offline -- -D warnings`, `cargo check --workspace --no-default-features --locked --offline`. Dùng HOME/XDG tạm, mock secret backend và session bus không tồn tại để tránh truy cập dịch vụ thật.
