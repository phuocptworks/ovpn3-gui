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

### Báo sai OTP hoặc mật khẩu ngay trong form

Bấm gửi xong, popup OTP và form đăng nhập ở nguyên với nhãn "Đang kiểm tra…". `state.authWatches` trong `ui/js/app.js` giữ một lượt theo dõi cho mỗi path profile, qua ba trạng thái `checking`, `retry`, `restarting`; gửi VPN A không làm mất kết quả VPN B. Máy chủ từ chối thì khung đỏ hiện ngay trong form, mã/mật khẩu vừa nhập đã được xóa.

App chỉ tự chuẩn bị phiên mới khi OTP vừa bị từ chối thuộc `ChallengeStatic`, hoặc form vừa gửi là login và profile có `can_auto_fill=false`. Với static challenge, ô OTP mới được bật và lấy focus để nhập mã khác ngay; phiên mới chưa liên hệ máy chủ trước lần gửi tiếp. Trường hợp còn lại (gồm dynamic challenge có mật khẩu lưu), ô nhập giữ vô hiệu hóa và nút chính đổi thành "Thử lại". Chỉ bấm nút đó mới gọi `connect_profile`, có thể tự điền credentials để lấy challenge mới. Mỗi lần gửi/bấm thử lại chỉ mở tối đa một phiên.

Watch giữ qua lúc IPC connect hoàn tất và snapshot chưa có prompt. Phiên retry được gắn theo attempt mới của đúng profile và session của attempt đó; chỉ chuyển form khi prompt đã xác minh xuất hiện, hoặc kết thúc khi phiên kết nối, lỗi hay biến mất. Trong cùng session, chỉ round cao hơn mới là prompt tiếp theo; snapshot `unverified` không kết thúc watch hoặc đổi binding. App kiểm lại readonly, freshness và trạng thái hủy ngay trước IPC connect. Popup A được ưu tiên tới khi xong; form lỗi B chờ sau popup đó.

Trong lúc kiểm tra hoặc restart, Hủy, X, Escape và Back cùng kết thúc watch, ngắt session hoặc hủy attempt tương ứng; prompt tới trễ không tự mở lại. Khi chưa gửi, X/Escape/Back vẫn chỉ rời form như trước. Binding bị dismiss được ghi trước khi đóng popup hoặc render; callback `close` bất đồng bộ chỉ xử lý binding của lần đóng đó.

Sai OTP hai lần liên tiếp vẫn đánh dấu `saved_suspect` và ngừng tự điền, vì máy chủ không cho biết sai mã hay sai mật khẩu. Form đăng nhập khi đó có nút "Dùng mật khẩu đã lưu"; app chỉ đọc Keyring khi người dùng bấm. `can_offer_saved()` và `use_saved_credential()` trong `src/service.rs` cùng kiểm bản ghi còn lưu, chưa thu hồi, đúng path và timestamp. Nếu lần từ chối gần nhất là `auth_rejected` không có OTP, mật khẩu đã bị từ chối trực tiếp: bản ghi đã gắn profile không được hiện nút hay dùng lại qua API. Bản ghi legacy chưa gắn profile giữ hành vi cũ. Trường DTO vẫn tên `can_use_saved_unbound`.

### Nhãn số lượng trong giao diện

`ui/js/i18n.js` trong `crates/ovpn3-desktop/` giữ hai bộ khóa VI/EN giống nhau. `t()` chọn biến thể trong `SINGULAR_MESSAGES` của ngôn ngữ hiện tại khi `params.count === 1` (riêng `logStatusSummary` dùng `params.total === 1`); các số lượng khác dùng chuỗi gốc. Sáu nhãn UI tiếng Anh có biến thể số ít; nhãn số phiên trên tray cũng dùng số ít ở một. Tiếng Việt giữ nguyên. Hàm thuần `session_count_label()` trong `src/tray.rs` có unit test EN/VI cho 0, 1 và 2 phiên. Kiểm tra bằng `node --test crates/ovpn3-desktop/ui/tests/ui.test.mjs`.

### Trang cần VPN này

Người dùng mở danh sách từ Thêm profile hoặc Chi tiết, trước hay sau khi kết nối. Rust chuẩn hóa URL/host, bỏ scheme, user info, port, path/query, `*.` đầu và dấu chấm cuối; chuyển IDN sang punycode để ghi, Unicode để hiển thị. Từ chối IP, localhost, `.local`, tên một nhãn, ký tự ngoài LDH, nhãn trên 63 ký tự, tên trên 253 ký tự và hậu tố công cộng trong bảng cục bộ. Dán nhiều mục ngăn bằng khoảng trắng, xuống dòng, tab, phẩy hoặc chấm phẩy; giới hạn 200 trang gồm mục có sẵn. Hàng sai chặn Lưu, overlap bằng/cha/con với VPN khác chỉ cảnh báo. Tìm kiếm xuất hiện từ 8 hàng. Chỉ bấm Gộp mới thay ít nhất ba mục con bằng miền cha; giữ các miền cha rộng hơn và các mục không liên quan.

`ovpn3-core/src/sites.rs` dùng bảng bảo thủ thay PSL đầy đủ: mọi nhãn đơn; `com/net/org/gov/edu/co/ac/info/name/int/biz/health/pro` đứng trước TLD hai chữ; cùng `github.io`, `vercel.app`, `web.app`, `appspot.com`, `pages.dev`, `netlify.app`, `cloudfront.net`, `azurewebsites.net`, `blogspot.com`, `herokuapp.com`, `workers.dev`. Không gộp thành `com.vn` hoặc các suffix này. Bảng nhỏ không bao phủ mọi public/private suffix; mở rộng phải có test hồi quy.

Daemon bỏ comments khi Fetch nên app lưu danh sách quản lý trong `config.json.vpn_sites[path]`, kèm `import_timestamp`. Nếu khóa này mất hoặc timestamp không khớp, mọi DOMAIN hiện tại trở thành mục có sẵn, chỉ đọc; app không đoán rồi xóa chúng. Rewrite chỉ bỏ đúng số lần xuất hiện của mục do app quản lý, từ cuối file, giữ các token khác trên dòng nhiều miền, `DOMAIN-SEARCH` và inline blocks. Thêm DOMAIN ngoài inline blocks rồi kiểm tra lại bằng `ovpn_meta` (kể cả giới hạn 1 MiB). Không đặt DNS server, route hoặc proxy, không dùng SetOption.

**Thay profile đã có:** một command `save_profile_sites` giữ khóa refresh/state, kiểm app writable, uid owner, profile không readonly/locked_down/public/ACL, không có attempt/login/reconnect đang chạy. Fetch và đọc toàn bộ thuộc tính, đọc lại ngay trước mutation. Nếu nội dung semantic không đổi, không ghi profile hay metadata.

1. Atomic ghi journal `sites_swap` với identity cũ và tên UUID riêng của app trước Import.
2. Một Import dưới tên tạm, giữ `persistent`/`single_use`; ghi identity mới vào journal, sao chép nguyên overrides, tags, dco, transfer_owner_session. Fetch và đọc properties để xác minh nội dung, quyền, owner và thuộc tính đã giữ.
3. Rename bản mới về tên gốc khi bản cũ vẫn còn (daemon cho trùng tên), rồi đọc xác minh. Nhờ vậy lỗi rename luôn còn bản cũ dùng được và tên dùng tra Keyring không bị mất sau khi xóa bản cũ.
4. Atomic chuyển favorite, last_selected, managed sites và bound_config sang path/timestamp mới; chỉ chuyển binding đã khớp identity cũ. Giữ username, mật khẩu, revoked/suspect, các khóa chưa biết. Cùng transaction ghi journal ready/migrated.
5. Persist `removal_started` và thời điểm gửi rồi gửi Remove bản cũ đúng một lần. Cuối cùng atomic dọn entry cũ và journal. Không gọi delete flow, không xóa Keyring, không ngắt/kết nối VPN.

Trước Remove cũ, lỗi chắc chắn dẫn tới rollback metadata về cũ trước, rồi mới dọn bản mới theo identity. Persist `cleanup_started` và thời điểm gửi trước Remove tạm để không replay sau crash. Nếu ghi đĩa lỗi, giữ object và journal thay vì xóa profile đang được binding trỏ tới. Khi khởi động, chỉ phục hồi object có journal UUID hợp lệ, owner/path/timestamp khớp; profile chỉ giống tên tạm không bị đụng. Crash trước Remove cũ rollback; crash sau Remove cũ hoàn tất metadata của bản mới.

Mutation timeout trả `Unknown`; app đọc lại thay vì replay. Cả `sites_swap` và `sites_import` lưu `mutation_sent_at` (giây Unix) trước Import và mỗi Remove cần theo dõi. Một hằng `SETTLE_SECONDS = 60` áp dụng ở startup lẫn refresh: trong kỳ chờ giữ cách xử lý cũ; hết kỳ chờ, dịch vụ đã trả lời hoặc bỏ lời gọi nên lần đọc mới làm căn cứ cho quyết định mới:

- Import chưa có identity và tra tên tạm vẫn không thấy object: dọn journal, không Import lại. Object tới sau khi journal đã dọn được bỏ qua, giống mọi object không chứng minh được là của app.
- Remove cũ còn mơ hồ nhưng identity cũ vẫn nguyên: không Remove cũ lần hai; atomic khôi phục favorite, last_selected và binding về cũ, bỏ metadata của mới, rồi dọn mới theo identity. Persist trạng thái rollback trước cleanup để crash vẫn phục hồi đúng.
- Cleanup còn mơ hồ và object mới vẫn khớp identity: gửi một Remove mới sau kỳ chờ, lưu mốc mới trước khi gửi. Nếu tiếp tục `Unknown`, phải chờ đủ một kỳ mới; object đã mất thì chỉ dọn journal.

Journal không còn khớp thực tế (old đã mất/đổi tên/đổi identity, new mất/đổi tên/đổi identity, lookup mơ hồ, owner journal sai hoặc tên tạm sai định dạng) không được chặn thao tác mãi. Khi mọi lần đọc D-Bus đều thành công, kể cả NotFound chắc chắn, app chờ cùng kỳ settle rồi đọc lại và atomic bỏ journal; đường này không Import, Remove hay Rename bất kỳ object VPN nào. Metadata favorite, last_selected, bound_config và vpn_sites ưu tiên identity cũ nếu còn khớp; nếu chỉ identity mới còn khớp thì chuyển sang mới, kể cả object đã đổi tên hoặc còn tên tạm. Nếu cả hai identity đều mất thì giữ metadata hiện có thay vì gán login sang object khác. Import journal bị lệch vẫn lưu managed list cho identity đã ghi còn khớp. Giữ unknown keys, thông tin đăng nhập và revoked/suspect; không nhận object chỉ theo tên để gán metadata. Ngoại lệ hoàn tất forward: old đã mất trước khi đánh dấu removal_started, new ready vẫn khớp identity và tên gốc thì sau kỳ settle hoàn tất metadata; nếu new còn tên tạm thì giữ object đó và bỏ journal. Rollback kiểm cả old và new trước khi chuyển metadata hoặc cleanup. Lỗi đọc (Denied, Unavailable, timeout) hoặc lỗi ghi config giữ journal và trả lỗi, chờ lần đọc/ghi thành công sau; không coi lỗi đọc là NotFound.

Đồng hồ chạy trong app dựa vào `Instant` sau khi neo giờ Unix, nên chỉnh giờ hệ thống không rút ngắn kỳ chờ đang chạy. Journal cũ thiếu mốc hoặc có mốc ở tương lai do đồng hồ lùi được neo lại và persist; chờ đủ 60 giây từ mốc mới, không mắc kẹt vĩnh viễn. Timer refresh hiện có chạy recovery kể cả khi không còn phiên; khi không có journal, kiểm tra chỉ đọc config cục bộ, không đánh thức configuration service. Lỗi recovery hiện trong snapshot và được gỡ khi phục hồi xong; không chứa text profile hoặc bí mật.

Connect luôn cho dùng bản gốc nếu đọc mới xác nhận owner/path/import_timestamp còn nguyên, dù swap journal chưa giải quyết xong. Trước khi kết nối, app đọc các phiên để chặn phiên thứ hai ở path cũ, path mới hoặc cùng tên logic. Bản thay thế và object tên tạm còn trong journal vẫn bị chặn. Guard cũng xét `sites_import` theo path đã ghi hoặc tên UUID đã reserve: object import có thể xuất hiện trước khi managed list được ghi; cho connect lúc đó có thể tạo phiên trên object sắp bị cleanup. Chỉ mở lại khi metadata hoàn tất và journal đã được dọn.

**Nhập profile:** màn Trang dùng Xong/Done chỉ cập nhật draft; Hủy/Back bỏ thay đổi màn con, Hủy Import bỏ cả draft. DOMAIN được ghép trước một Import duy nhất. Import có sites dùng journal `sites_import` và tên UUID, xác minh Fetch, rồi rename tên đích và atomic ghi managed list. Nếu Import thành công nhưng metadata chưa ghi, khởi động sau hoàn tất danh sách khi object đã mang tên đích; object còn tên tạm được dọn theo journal. Không replay Import/Rename khi timeout. Nhập không có sites giữ luồng cũ.

**Phiên đang chạy:** session có config_path cũ được ánh xạ qua config_name chỉ khi tên đó là duy nhất; mọi màn và tray nhận cùng snapshot đã ánh xạ. Chênh path cùng identity managed còn lưu làm hiện “Đã lưu. Danh sách mới có hiệu lực từ lần kết nối sau.” kể cả sau restart và kể cả danh sách mới rỗng. Không cho tạo phiên thứ hai của profile đó. Nếu tên trùng gây ánh xạ mơ hồ, không đoán profile: chặn swap khi còn phiên cùng tên, chặn connect từ phiên mồ côi cùng tên, báo ngắt phiên đó trước khi tiếp tục. Profile trùng tên đã ngắt vẫn sửa riêng theo path.

“Kết nối lại ngay” là command riêng từ click của người dùng: reserve profile trước mọi khóa chờ, Disconnect một lần, chờ object phiên cũ mất/identity thay (tối đa 10 giây), refresh rồi đi đường connect/auth thường để OTP, passphrase và login hoạt động. Lỗi hoặc timeout dừng; Save không gọi command này. Refresh và auth không tự rời màn sites; back trả đúng màn đã mở nó.

Danh sách chỉ tác động phân giải DNS qua VPN theo hành vi OpenVPN 3/systemd-resolved; không ép lưu lượng URL hoặc ứng dụng dùng DNS riêng. Khi phiên mới của profile có managed sites đã connected, app đọc `/sys/class/net/<dev>/ifindex`, resolve1 Manager.GetLink rồi Link.DNS; không có DNS thì hiện thông báo trong Chi tiết, ghi nhớ kết quả theo identity phiên. Resolve1 không dùng được thì im lặng. Phiên cũ trước reconnect không bị kiểm theo danh sách mới.

Kiểm chứng: `ui/tests/ui.test.mjs`, các unit tests `ovpn3-core::sites`/session mapping và `ovpn3-desktop/tests/sites.rs` (private D-Bus trong /tmp, fault injection ở các lệnh ghi, lỗi đĩa, crash journals và click đồng thời). Test timeout dùng deadline thật 10 giây; cần quyền tạo Unix socket. Không chạy app hoặc VPN thật để kiểm tính năng này khi đang có phiên sử dụng.
