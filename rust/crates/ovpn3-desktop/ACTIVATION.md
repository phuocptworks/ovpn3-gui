# Kích hoạt cửa sổ qua Unix socket

`main()` lấy khóa single-instance trước config, Keyring và D-Bus. `Instance` giữ khóa và hai listener suốt vòng đời desktop.

`shell.rs` phục vụ listener chính và legacy trên hai luồng riêng để việc chờ `ACTIVATE [token]\n` không chặn yêu cầu legacy `show`. Listener legacy chỉ có khi `Instance::acquire` cho phép; data-root cô lập không bind socket legacy thật.

Cả hai đường nhận đều kiểm tra peer UID bằng `SO_PEERCRED`. Legacy đọc đúng bốn byte với timeout một giây và chỉ chấp nhận `show`. Listener chính trả `ACK\n`; legacy giữ giao thức cũ, không trả ACK.

Kiểm thử: `cargo test -p ovpn3-desktop --no-default-features --locked --offline --test m2b_activation`. Sandbox chặn AF_UNIX sẽ khiến test thất bại rõ ràng, không âm thầm bỏ qua. Test này kiểm tra parser/bộ nhận; chưa phải kiểm chứng cửa sổ show/focus trên desktop thật.
