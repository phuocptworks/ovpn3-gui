// Complete VI + EN catalog with strict 100% key parity (K-01, K-22, K-40)

export const SOURCE_REPO_URL = "https://github.com/phuocptworks/ovpn3-gui";

export const MESSAGES = {
  vi: {
    "sitesTitle": "Trang cần VPN này",
    "sitesDescription": "Khi bật VPN này, máy sẽ tìm các trang dưới đây qua nó.",
    "sitesInput": "Dán link hoặc tên miền",
    "sitesSearch": "Tìm trong danh sách...",
    "sitesSearchAria": "Tìm trong danh sách",
    "sitesAdd": "Thêm",
    "sitesEdit": "Sửa",
    "sitesNone": "Chưa có",
    "sitesOptional": "Không bắt buộc",
    "sitesCount": "{count} trang",
    "sitesInvalidCount": "{count} dòng cần sửa",
    "sitesAdded": "vừa thêm {count}",
    "sitesDuplicates": "bỏ {count} dòng trùng",
    "sitesExisting": "Có sẵn trong file VPN",
    "sitesOverlap": "Đã khai ở VPN {profile}. Khi bật cả hai, trang có thể mở nhầm VPN.",
    "sitesEmpty": "Chưa có trang nào.\nVPN vẫn chạy bình thường nếu để trống.",
    "sitesNoMatch": "Không có trang phù hợp.",
    "sitesMergeHint": "{count} trang cùng thuộc {parent}. Gộp lại thì mọi trang của miền này đều dùng VPN.",
    "sitesMerge": "Gộp thành {parent}",
    "sitesDone": "Xong",
    "sitesSaved": "Đã lưu. Danh sách mới có hiệu lực từ lần kết nối sau.",
    "sitesReconnect": "Kết nối lại ngay",
    "sitesNoDns": "VPN này không cấp DNS nên danh sách trang không có tác dụng.",
    "sitesRemove": "Xóa {site}",
    "sitesError.ip": "Không dùng được địa chỉ IP. Hãy nhập tên miền.",
    "sitesError.local": "Không dùng được localhost hoặc tên miền .local.",
    "sitesError.single_label": "Hãy nhập tên miền có ít nhất hai phần.",
    "sitesError.too_long": "Tên miền vượt 253 ký tự hoặc một phần vượt 63 ký tự.",
    "sitesError.public_suffix": "Hãy nhập tên miền riêng, không dùng hậu tố công cộng.",
    "sitesError.invalid": "Tên miền không hợp lệ. Hãy kiểm tra lại.",
    "sitesError.limit": "Chỉ thêm tối đa 200 trang.",
    "error.SitesBusy": "Đang kết nối hoặc đăng nhập bằng profile này. Hãy thử lại khi xong.",
    "error.SitesAmbiguousName": "Trùng tên profile của phiên VPN này. Hãy ngắt phiên đó trước khi tiếp tục.",
    "error.SitesNotEditable": "Chỉ sửa được profile riêng của bạn, không bị khóa, không chỉ đọc và không chia sẻ.",
    editCredentials: "Sửa",
    addCredentials: "Nhập",
    editCredentialsTitle: "Sửa đăng nhập",
    keepPassword: "Để trống nếu không đổi",
    saveCredentialsLabel: "Lưu",
    // App & chrome
    appName: "ovpn3-gui",
    appSubtitle: "Ứng dụng độc lập cho OpenVPN 3 Linux",
    logWindowTitle: "Nhật ký ovpn3-gui",
    readonlyBadge: "Chỉ đọc",
    readonlyTooltip: "Đang ở chế độ chỉ đọc",
    freshnessUnverifiedBanner: "Chưa cập nhật được, đang hiện dữ liệu cũ",
    accessUnverifiedBadge: "Chưa đọc được",
    statusDisconnected: "Chưa kết nối",
    statusConnected: "Đã kết nối",
    statusConnecting: "Đang kết nối...",
    statusReconnecting: "Đang kết nối lại...",
    statusWaiting: "Đang chờ xác thực",
    statusDisconnecting: "Đang ngắt...",
    statusPaused: "Tạm dừng",
    statusFailed: "Kết nối thất bại",
    statusUnknown: "Chưa rõ trạng thái",
    statusActiveCount: "{count} VPN đang hoạt động",
    statusActiveShort: "{count} hoạt động",

    // Footer & navigation
    manageProfiles: "Quản lý profile",
    logs: "Nhật ký",
    logsFull: "Nhật ký",
    backToHero: "Quay lại",
    back: "Quay lại",
    close: "Đóng",
    cancel: "Hủy",
    dismiss: "Bỏ qua",
    confirm: "Xác nhận",
    attemptUnknownHint: "Chưa rõ kết quả",
    retry: "Thử lại",
    continueBtn: "Tiếp tục",
    connect: "Kết nối",
    disconnect: "Ngắt",
    disconnecting: "Đang ngắt...",
    authenticate: "Xác thực",
    connectMoreVpn: "Kết nối thêm VPN",
    addProfile: "Thêm profile",
    addShort: "Thêm",
    refreshList: "Tải lại",
    refreshShort: "Tải lại",
    settings: "Cài đặt",
    helpAndAbout: "Trợ giúp",
    quitApp: "Thoát",
    stayBtn: "Quay lại",

    // Hero & metrics
    downLabel: "Tải xuống",
    upLabel: "Tải lên",
    totalPrefix: "Tổng: {value}",
    serverLabel: "Máy chủ",
    protocolLabel: "Giao thức",
    authLabel: "Xác thực",
    credentialsLabel: "Đăng nhập",
    reconnectLine1: "{name} bị gián đoạn",
    reconnectLine2: "Đang tự động kết nối lại...",
    slowConnectTitle: "Lâu chưa kết nối được",
    slowConnectHint: "Kiểm tra mạng hoặc máy chủ VPN.",
    slowConnectOtherVpn: "Thử ngắt VPN khác rồi kết nối lại.",
    chartScalePeak: "Đỉnh: {value}",

    // List & Search & Empty
    vpnListTitle: "Danh sách VPN",
    connectMoreTitle: "Kết nối thêm VPN",
    searchPlaceholder: "Tìm profile...",
    searchManagePlaceholder: "Tìm trong {count} profile...",
    searchMatchCount: "{count} profile phù hợp",
    searchEmpty: "Không tìm thấy profile.",
    emptyTitle: "Thêm VPN đầu tiên",
    emptyDesc: "Dùng tệp .ovpn do bên quản lý VPN cung cấp.",
    dropzoneTitle: "Kéo tệp .ovpn vào đây",
    dropzoneSub: "Hoặc chọn tệp trên máy",
    pickOvpnFile: "Chọn tệp .ovpn",
    manageSummary: "{favs} yêu thích · {active} đang hoạt động",
    profileSaved: "Đã lưu",
    profileSavedConfirm: "Đã lưu, cần xác nhận",
    profileNotSaved: "Chưa lưu",
    profileSuspect: "Cần nhập lại mật khẩu",
    profileErrorAuthRejected: "Sai tên đăng nhập hoặc mật khẩu",
    profileErrorAuthRejectedOtp: "Sai mật khẩu hoặc mã OTP",
    profileErrorConnectFailed: "Kết nối thất bại",
    profileErrorCompressionBlocked: "Cài đặt nén chưa phù hợp",
    compressionAllowed: "Đã cho phép nhận dữ liệu nén từ máy chủ cho {name}.",
    authFillFields: "Nhập đủ các ô.",
    profileConnectionDropped: "VPN đã bị ngắt",
    profileConnectFailedDetail: "OpenVPN 3 không cho app biết lý do.",
    profileConnectionDroppedDetail: "App không ngắt VPN này. Có thể do máy chủ, mạng hoặc công cụ khác.",
    passwordNotSaved: "Mật khẩu vừa nhập chưa được lưu.",
    profileCompressionLocked: "App không tự sửa được. Hỏi người quản trị VPN.",
    profileCompressionDetail: "Bấm Kết nối để thử lại, app sẽ tự sửa.",
    slowConnectSameServer: "Trùng máy chủ với {name} đang bật. Thử ngắt {name} rồi kết nối lại.",
    profileUnusable: "Không khả dụng",
    forgetAction: "Quên",
    profileDetailTitle: "Chi tiết profile",
    deleteProfile: "Xóa profile",
    activeViaDevice: "Đang hoạt động · {device}",

    // Auth / Login / Web / OTP / Keyring
    loginHeading: "Đăng nhập",
    usernameLabel: "Tên đăng nhập",
    passwordLabel: "Mật khẩu",
    rememberKeyring: "Ghi nhớ đăng nhập",
    useSavedPasswordBtn: "Dùng mật khẩu đã lưu",
    keyringLockedReadWarn: "Keyring đang khóa. Mở khóa, hoặc nhập tay cho lần này.",
    savedPasswordRejected: "Mật khẩu đã lưu bị từ chối. Hãy nhập lại.",
    authChecking: "Đang kiểm tra…",
    savedPasswordRetryHint: "Bị từ chối 2 lần. Nếu chỉ sai OTP, dùng mật khẩu đã lưu.",
    savedPasswordRejectedTwice: "Đăng nhập bị từ chối 2 lần. Hãy nhập lại mật khẩu.",
    savedPasswordNeededAgain: "Cần nhập lại mật khẩu.",
    authRejectedHint: "Sai tên đăng nhập hoặc mật khẩu.",
    authRejectedOtpHint: "Sai mật khẩu hoặc mã OTP.",
    typedAuthHeading: "Xác thực bổ sung",
    typedPrivateKeyHeading: "Mật khẩu khóa riêng",
    typedProxyHeading: "Xác thực Proxy",
    typedPkcs11Heading: "Mã PIN PKCS#11",
    typedAuthNote: "Chỉ dùng cho kết nối này, không lưu vào Keyring.",
    typedAuthUnsupported: "Chưa hỗ trợ kiểu xác thực này. Hãy hủy và kiểm tra cấu hình.",
    webAuthHeading: "Xác thực trình duyệt",
    webAuthDesc: "Đăng nhập trên trình duyệt qua liên kết này.",
    webAuthOpenBtn: "Mở trang xác thực",
    otpTitle: "Nhập mã xác thực",
    otpPromptDesc: "Nhập mã 6 số từ ứng dụng xác thực.",
    otpFlexDesc: "Nhập hoặc dán mã xác thực.",
    otpOnceNote: "Mã chỉ dùng một lần.",
    otpSwitchToFlex: "Mã dài hơn 6 ký tự",
    otpSwitchToBoxes: "Quay lại 6 ô",
    otpIncompleteHint: "Chưa nhập đủ mã.",
    otpChangeSavedPassword: "Đổi mật khẩu đã lưu",
    keyringTitle: "Chưa lưu được mật khẩu",
    keyringWarnText: "VPN vẫn đang kết nối.",
    keyringExplain: "Mở khóa Keyring rồi thử lưu lại, hoặc chỉ dùng lần này.",
    keyringRetry: "Thử lưu lại",
    keyringUseOnce: "Dùng một lần",

    // Import & Delete & Forget & Quit modals
    importHeading: "Thêm profile",
    importFileSub: "Tệp cấu hình OpenVPN",
    importNameLabel: "Tên hiển thị",
    importFavoriteLabel: "Thêm vào yêu thích",
    importAuthUserPass: "Tên đăng nhập & mật khẩu",
    importAuthUserPassOtp: "Tên đăng nhập, mật khẩu & OTP",
    importAuthCert: "Chứng chỉ tích hợp",
    importNameRequired: "Hãy nhập tên hiển thị.",
    deleteModalTitle: "Xóa profile?",
    deleteModalDesc: "Xóa profile cùng tên đăng nhập và mật khẩu đã lưu.",
    deleteModalFileNote: "Tệp .ovpn gốc không bị xóa.",
    forgetModalTitle: "Xóa thông tin đăng nhập?",
    forgetModalDesc: "Xóa tên đăng nhập và mật khẩu đã lưu của profile này.",
    forgetModalNote: "Profile vẫn giữ nguyên, lần kết nối sau cần nhập lại.",
    forgetConfirmBtn: "Xóa thông tin",
    quitModalTitle: "Thoát ovpn3-gui?",
    quitModalDesc: "Kết nối đang chờ xác thực sẽ bị hủy. VPN đã kết nối vẫn chạy.",

    // Settings (EXACTLY 4 OPTIONS — K-09)
    settingsGroupUi: "Giao diện",
    settingsGroupBg: "Hoạt động nền",
    settingTheme: "Chủ đề",
    themeSystem: "Theo hệ thống",
    themeDark: "Nền tối",
    themeLight: "Nền sáng",
    settingLanguage: "Ngôn ngữ",
    settingAutostart: "Khởi động khi đăng nhập",
    settingMinimizeToTray: "Thu nhỏ xuống tray khi đóng",
    autostartFailed: "Không đổi được cài đặt khởi động. Đã giữ như cũ.",

    // Help & About (K-15)
    helpItem1Title: "Thêm VPN",
    helpItem1Desc: "Vào Quản lý profile, bấm Thêm, hoặc kéo tệp .ovpn vào cửa sổ.",
    helpItem2Title: "Kết nối nhiều VPN",
    helpItem2Desc: "Bấm Kết nối cạnh từng profile. Mỗi VPN có nút Ngắt riêng.",
    helpItem3Title: "Thao tác từ tray",
    helpItem3Desc: "Bấm icon tray để xem VPN đang chạy hoặc mở lại cửa sổ.",
    sourceCode: "Mã nguồn",

    // LogWindow (K-22..K-24)
    allSessions: "Tất cả phiên",
    redactSensitive: "Ẩn thông tin nhạy cảm",
    previewBtn: "Xem trước",
    hidePreviewBtn: "Ẩn xem trước",
    copyBtn: "Sao chép",
    clearLogsBtn: "Xóa nhật ký",
    logEmpty: "Chưa có sự kiện nào.",
    logStatusSummary: "{total} sự kiện · Đã chọn {selected}",
    logUnreadPill: "↓ {count} mục mới",
    logPreviewTitle: "Nội dung sẽ sao chép",
    logPreviewCount: "{count} dòng đã chọn",
    logCopiedToast: "Đã sao chép {count} mục.",
    logCopyFailedToast: "Không sao chép được.",
    logCtxCopy: "Sao chép ({count} mục)",
    logCtxSelectAll: "Chọn tất cả",
    logCtxPreview: "Xem trước",
    logClearTitle: "Xóa nhật ký?",
    logClearScopeAll: "Xóa nhật ký của tất cả phiên.",
    logClearScopeOne: "Xóa nhật ký của phiên \"{session}\".",
    logRedactedTag: "[đã ẩn]",

    // 6 allowlist log codes (K-22)
    "log.connected": "Đã kết nối VPN.",
    "log.ended": "Phiên VPN đã kết thúc.",
    "log.waiting": "Đang chờ xác thực.",
    "log.reconnecting": "Mất kết nối, đang kết nối lại.",
    "log.denied": "Bị từ chối quyền truy cập.",
    "log.unknown": "Sự kiện chưa rõ.",

    // 2 AppNoticeCodes (P-13)
    "notice.keyring_duplicate": "Keyring có mật khẩu trùng, đang dùng mục mới nhất.",
    "notice.plaintext_left": "config.json còn mật khẩu cũ chưa mã hóa. Kết nối lại để chuyển vào Keyring.",

    // 13 ErrorCodes (ipc-contract.md)
    "error.Canceled": "Đã hủy.",
    "error.ReadOnly": "Đang ở chế độ chỉ đọc, không thể thay đổi.",
    "error.Denied": "Không đủ quyền thực hiện.",
    "error.NotFound": "Không tìm thấy mục này.",
    "error.Unavailable": "OpenVPN 3 hoặc dịch vụ hệ thống chưa sẵn sàng.",
    "error.DuplicateConfigName": "Tên này đã có. Hãy chọn tên khác.",
    "error.InvalidInput": "Dữ liệu không hợp lệ.",
    "error.ExternalFileRefs": "Không nhập được vì tệp .ovpn cần tệp khác: {details}.",
    "error.KeyringLocked": "Keyring đang khóa.",
    "error.KeyringUnavailable": "Không truy cập được Keyring.",
    "error.HandleRevoked": "Phiên xác thực không còn hiệu lực. Hãy thử lại.",
    "error.AuthRejected": "Sai tên đăng nhập hoặc mật khẩu.",
    "error.Unknown": "Chưa xác định được kết quả thao tác. Hãy kiểm tra lại trạng thái.",

    // ARIA labels for icon-only buttons (K-40)
    "aria.appMenu": "Menu ứng dụng",
    "aria.back": "Quay lại",
    "aria.close": "Đóng",
    "aria.clearSearch": "Xóa từ khóa tìm kiếm",
    "aria.showPassword": "Hiện mật khẩu",
    "aria.hidePassword": "Ẩn mật khẩu",
    "aria.starAdd": "Thêm vào mục yêu thích",
    "aria.starRemove": "Bỏ khỏi mục yêu thích",
    "aria.dismissNotice": "Ẩn thông báo",
    "aria.heroChart": "Biểu đồ lưu lượng mạng 60 giây",
    "aria.sparkline": "Biểu đồ lưu lượng thu gọn",
    "aria.searchProfiles": "Tìm profile",
    "aria.otpDigit": "Ký tự OTP thứ {index}",
    "aria.otpFreeInput": "Mã xác thực đầy đủ",
    "aria.logFilter": "Lọc nhật ký theo phiên",
    "aria.logList": "Danh sách sự kiện nhật ký",
  },

  en: {
    "sitesTitle": "Sites that need this VPN",
    "sitesDescription": "When this VPN is on, your computer looks up the sites below through it.",
    "sitesInput": "Paste links or domain names",
    "sitesSearch": "Search this list...",
    "sitesSearchAria": "Search this list",
    "sitesAdd": "Add",
    "sitesEdit": "Edit",
    "sitesNone": "None yet",
    "sitesOptional": "Optional",
    "sitesCount": "{count} sites",
    "sitesInvalidCount": "{count} rows need fixing",
    "sitesAdded": "added {count}",
    "sitesDuplicates": "skipped {count} duplicates",
    "sitesExisting": "Already in the VPN file",
    "sitesOverlap": "Also listed in VPN {profile}. With both on, this site may use the wrong VPN.",
    "sitesEmpty": "No sites yet.\nThe VPN works normally with this list empty.",
    "sitesNoMatch": "No matching sites.",
    "sitesMergeHint": "{count} sites share {parent}. Merging makes every site under this domain use the VPN.",
    "sitesMerge": "Merge into {parent}",
    "sitesDone": "Done",
    "sitesSaved": "Saved. The new list takes effect on the next connection.",
    "sitesReconnect": "Reconnect now",
    "sitesNoDns": "This VPN provides no DNS servers, so the sites list has no effect.",
    "sitesRemove": "Remove {site}",
    "sitesError.ip": "IP addresses cannot be used. Enter a domain name.",
    "sitesError.local": "Localhost and .local domains cannot be used.",
    "sitesError.single_label": "Enter a domain name with at least two labels.",
    "sitesError.too_long": "The domain exceeds 253 characters or a label exceeds 63 characters.",
    "sitesError.public_suffix": "Enter your own domain, not a public suffix.",
    "sitesError.invalid": "Invalid domain name. Check it and try again.",
    "sitesError.limit": "You can add up to 200 sites.",
    "error.SitesBusy": "This profile is connecting or signing in. Try again when it finishes.",
    "error.SitesAmbiguousName": "Duplicate VPN profile names. Disconnect that session before continuing.",
    "error.SitesNotEditable": "Only your own unlocked, writable, unshared profiles can be edited.",
    editCredentials: "Edit",
    addCredentials: "Add",
    editCredentialsTitle: "Edit login",
    keepPassword: "Leave blank to keep",
    saveCredentialsLabel: "Save",
    // App & chrome
    appName: "ovpn3-gui",
    appSubtitle: "Standalone Linux GUI for OpenVPN 3",
    logWindowTitle: "ovpn3-gui Logs",
    readonlyBadge: "Read-only",
    readonlyTooltip: "Read-only mode",
    freshnessUnverifiedBanner: "Could not refresh, showing older data",
    accessUnverifiedBadge: "Could not read",
    statusDisconnected: "Disconnected",
    statusConnected: "Connected",
    statusConnecting: "Connecting...",
    statusReconnecting: "Reconnecting...",
    statusWaiting: "Waiting for authentication",
    statusDisconnecting: "Disconnecting...",
    statusPaused: "Paused",
    statusFailed: "Connection failed",
    statusUnknown: "Unknown status",
    statusActiveCount: "{count} active VPNs",
    statusActiveShort: "{count} active",

    // Footer & navigation
    manageProfiles: "Manage profiles",
    logs: "Logs",
    logsFull: "Logs",
    backToHero: "Back",
    back: "Back",
    close: "Close",
    cancel: "Cancel",
    dismiss: "Dismiss",
    confirm: "Confirm",
    attemptUnknownHint: "Result unknown",
    retry: "Retry",
    continueBtn: "Continue",
    connect: "Connect",
    disconnect: "Disconnect",
    disconnecting: "Disconnecting...",
    authenticate: "Authenticate",
    connectMoreVpn: "Connect another VPN",
    addProfile: "Add profile",
    addShort: "Add",
    refreshList: "Refresh",
    refreshShort: "Refresh",
    settings: "Settings",
    helpAndAbout: "Help",
    quitApp: "Quit",
    stayBtn: "Go back",

    // Hero & metrics
    downLabel: "Download",
    upLabel: "Upload",
    totalPrefix: "Total: {value}",
    serverLabel: "Server",
    protocolLabel: "Protocol",
    authLabel: "Authentication",
    credentialsLabel: "Credentials",
    reconnectLine1: "{name} interrupted",
    reconnectLine2: "Reconnecting automatically...",
    slowConnectTitle: "Taking longer than usual",
    slowConnectHint: "Check your network or the VPN server.",
    slowConnectOtherVpn: "Try disconnecting the other VPN, then connect again.",
    chartScalePeak: "Peak: {value}",

    // List & Search & Empty
    vpnListTitle: "VPN profiles",
    connectMoreTitle: "Connect another VPN",
    searchPlaceholder: "Search profiles...",
    searchManagePlaceholder: "Search in {count} profiles...",
    searchMatchCount: "{count} matching profiles",
    searchEmpty: "No profiles found.",
    emptyTitle: "Add your first VPN",
    emptyDesc: "Use the .ovpn file from your VPN administrator.",
    dropzoneTitle: "Drop an .ovpn file here",
    dropzoneSub: "Or choose a file",
    pickOvpnFile: "Choose .ovpn file",
    manageSummary: "{favs} favorite · {active} active",
    profileSaved: "Saved",
    profileSavedConfirm: "Saved, needs confirmation",
    profileNotSaved: "Not saved",
    profileSuspect: "Password needed again",
    profileErrorAuthRejected: "Incorrect username or password",
    profileErrorAuthRejectedOtp: "Wrong password or OTP",
    profileErrorConnectFailed: "Connection failed",
    profileErrorCompressionBlocked: "Compression setting mismatch",
    compressionAllowed: "Allowed {name} to receive compressed data from the server.",
    authFillFields: "Fill in every field.",
    profileConnectionDropped: "VPN was disconnected",
    profileConnectFailedDetail: "OpenVPN 3 did not tell the app why.",
    profileConnectionDroppedDetail: "The server, the network or another tool may have disconnected this VPN.",
    passwordNotSaved: "The password you entered was not saved.",
    profileCompressionLocked: "The app cannot fix this. Ask your VPN administrator.",
    profileCompressionDetail: "Press Connect to try again. The app will fix this.",
    slowConnectSameServer: "Same server as {name}, which is on. Try disconnecting {name}, then connect again.",
    profileUnusable: "Unavailable",
    forgetAction: "Forget",
    profileDetailTitle: "Profile details",
    deleteProfile: "Delete profile",
    activeViaDevice: "Active · {device}",

    // Auth / Login / Web / OTP / Keyring
    loginHeading: "Sign in",
    usernameLabel: "Username",
    passwordLabel: "Password",
    rememberKeyring: "Remember sign-in",
    useSavedPasswordBtn: "Use saved password",
    keyringLockedReadWarn: "Keyring is locked. Unlock it, or type the details this time.",
    savedPasswordRejected: "Saved password was rejected. Enter it again.",
    authChecking: "Checking…",
    savedPasswordRetryHint: "Rejected twice. If only the OTP was wrong, use the saved password.",
    savedPasswordRejectedTwice: "Sign-in was rejected twice. Enter your password again.",
    savedPasswordNeededAgain: "Enter your password again.",
    authRejectedHint: "Incorrect username or password.",
    authRejectedOtpHint: "Wrong password or OTP.",
    typedAuthHeading: "Additional authentication",
    typedPrivateKeyHeading: "Private key passphrase",
    typedProxyHeading: "Proxy credentials",
    typedPkcs11Heading: "PKCS#11 PIN",
    typedAuthNote: "Used for this connection only, not saved to Keyring.",
    typedAuthUnsupported: "This sign-in type is not supported. Cancel and check the configuration.",
    webAuthHeading: "Browser sign-in",
    webAuthDesc: "Sign in from your browser with this link.",
    webAuthOpenBtn: "Open sign-in page",
    otpTitle: "Verification code",
    otpPromptDesc: "Enter the 6-digit code from your authenticator.",
    otpFlexDesc: "Enter or paste your code.",
    otpOnceNote: "The code works once.",
    otpSwitchToFlex: "Code is longer than 6",
    otpSwitchToBoxes: "Back to 6 boxes",
    otpIncompleteHint: "The code is incomplete.",
    otpChangeSavedPassword: "Change saved password",
    keyringTitle: "Password not saved",
    keyringWarnText: "The VPN is still connected.",
    keyringExplain: "Unlock Keyring and retry, or use the password this time only.",
    keyringRetry: "Retry save",
    keyringUseOnce: "Use once",

    // Import & Delete & Forget & Quit modals
    importHeading: "Add profile",
    importFileSub: "OpenVPN configuration file",
    importNameLabel: "Display name",
    importFavoriteLabel: "Add to favorites",
    importAuthUserPass: "Username & password",
    importAuthUserPassOtp: "Username, password & OTP",
    importAuthCert: "Embedded certificate",
    importNameRequired: "Enter a display name.",
    deleteModalTitle: "Delete profile?",
    deleteModalDesc: "Deletes the profile and its saved username and password.",
    deleteModalFileNote: "The original .ovpn file is not deleted.",
    forgetModalTitle: "Forget saved credentials?",
    forgetModalDesc: "Removes the saved username and password for this profile.",
    forgetModalNote: "The profile stays. You will sign in again next time.",
    forgetConfirmBtn: "Forget",
    quitModalTitle: "Quit ovpn3-gui?",
    quitModalDesc: "Connections waiting for sign-in will be cancelled. Connected VPNs keep running.",

    // Settings (EXACTLY 4 OPTIONS — K-09)
    settingsGroupUi: "Appearance",
    settingsGroupBg: "Background",
    settingTheme: "Theme",
    themeSystem: "Follow system",
    themeDark: "Dark",
    themeLight: "Light",
    settingLanguage: "Language",
    settingAutostart: "Start at login",
    settingMinimizeToTray: "Minimize to tray on close",
    autostartFailed: "Could not change start at login. Kept the old setting.",

    // Help & About (K-15)
    helpItem1Title: "Add VPN",
    helpItem1Desc: "In Manage profiles, click Add, or drop an .ovpn file into the window.",
    helpItem2Title: "Multiple VPNs",
    helpItem2Desc: "Click Connect next to each profile. Each VPN has its own Disconnect.",
    helpItem3Title: "System tray",
    helpItem3Desc: "Use the tray icon to see active VPNs or reopen the window.",
    sourceCode: "Source code",

    // LogWindow (K-22..K-24)
    allSessions: "All sessions",
    redactSensitive: "Hide sensitive details",
    previewBtn: "Preview",
    hidePreviewBtn: "Hide preview",
    copyBtn: "Copy",
    clearLogsBtn: "Clear logs",
    logEmpty: "No events recorded yet.",
    logStatusSummary: "{total} events · {selected} selected",
    logUnreadPill: "↓ {count} new",
    logPreviewTitle: "Text to copy",
    logPreviewCount: "{count} selected lines",
    logCopiedToast: "Copied {count} entries.",
    logCopyFailedToast: "Could not copy.",
    logCtxCopy: "Copy ({count} selected)",
    logCtxSelectAll: "Select all",
    logCtxPreview: "Preview",
    logClearTitle: "Clear logs?",
    logClearScopeAll: "Clears logs for every session.",
    logClearScopeOne: "Clears logs for \"{session}\".",
    logRedactedTag: "[redacted]",

    // 6 allowlist log codes (K-22)
    "log.connected": "VPN session connected.",
    "log.ended": "VPN session ended.",
    "log.waiting": "Waiting for sign-in.",
    "log.reconnecting": "Connection lost, reconnecting.",
    "log.denied": "Access denied.",
    "log.unknown": "Unknown event.",

    // 2 AppNoticeCodes (P-13)
    "notice.keyring_duplicate": "Keyring has duplicate passwords, using the newest one.",
    "notice.plaintext_left": "config.json still has an old unencrypted password. Reconnect to move it to Keyring.",

    // 13 ErrorCodes (ipc-contract.md)
    "error.Canceled": "Cancelled.",
    "error.ReadOnly": "Read-only mode, changes are off.",
    "error.Denied": "Permission denied.",
    "error.NotFound": "Item not found.",
    "error.Unavailable": "OpenVPN 3 or a system service is not ready.",
    "error.DuplicateConfigName": "This name is taken. Choose another one.",
    "error.InvalidInput": "Invalid input.",
    "error.ExternalFileRefs": "Cannot import: this .ovpn file needs other files: {details}.",
    "error.KeyringLocked": "Keyring is locked.",
    "error.KeyringUnavailable": "Cannot access Keyring.",
    "error.HandleRevoked": "This sign-in request is no longer valid. Try again.",
    "error.AuthRejected": "Incorrect username or password.",
    "error.Unknown": "The result of the action is unknown. Check the current state.",

    // ARIA labels for icon-only buttons (K-40)
    "aria.appMenu": "Application menu",
    "aria.back": "Go back",
    "aria.close": "Close",
    "aria.clearSearch": "Clear search query",
    "aria.showPassword": "Show password",
    "aria.hidePassword": "Hide password",
    "aria.starAdd": "Add to favorites",
    "aria.starRemove": "Remove from favorites",
    "aria.dismissNotice": "Dismiss notice",
    "aria.heroChart": "60-second network traffic chart",
    "aria.sparkline": "Compact traffic sparkline",
    "aria.searchProfiles": "Search profiles",
    "aria.otpDigit": "OTP character {index}",
    "aria.otpFreeInput": "Full verification code",
    "aria.logFilter": "Filter logs by session",
    "aria.logList": "Event log list",
  },
};

export const ALLOWED_LOG_CODES = Object.freeze([
  "connected",
  "ended",
  "waiting",
  "reconnecting",
  "denied",
  "unknown",
]);

export const ERROR_CODES = Object.freeze([
  "SitesBusy", "SitesAmbiguousName", "SitesNotEditable",
  "Canceled",
  "ReadOnly",
  "Denied",
  "NotFound",
  "Unavailable",
  "DuplicateConfigName",
  "InvalidInput",
  "ExternalFileRefs",
  "KeyringLocked",
  "KeyringUnavailable",
  "HandleRevoked",
  "AuthRejected",
  "Unknown",
]);

export const APP_NOTICE_CODES = Object.freeze([
  "keyring_duplicate",
  "plaintext_left",
]);

export function normalizeLang(lang) {
  return lang === "en" ? "en" : "vi";
}

const SINGULAR_MESSAGES = {
  en: {
    sitesCount: "{count} site",
    sitesMergeHint: "{count} site shares {parent}. Merging makes every site under this domain use the VPN.",
    sitesInvalidCount: "{count} row needs fixing",
    sitesDuplicates: "skipped {count} duplicate",
    statusActiveCount: "{count} active VPN",
    searchManagePlaceholder: "Search in {count} profile...",
    searchMatchCount: "{count} matching profile",
    logPreviewCount: "{count} selected line",
    logCopiedToast: "Copied {count} entry.",
    logStatusSummary: "{total} event · {selected} selected",
  },
};

export function t(lang, key, params = {}) {
  const selectedLang = normalizeLang(lang);
  const dict = MESSAGES[selectedLang];
  const count = key === "logStatusSummary" ? params.total : params.count;
  let template = (count === 1 ? SINGULAR_MESSAGES[selectedLang]?.[key] : undefined) ?? dict[key];
  if (template === undefined) {
    template = MESSAGES.vi[key] ?? key;
  }
  return String(template).replace(/\{(\w+)\}/g, (_, name) =>
    params[name] !== undefined && params[name] !== null ? String(params[name]) : ""
  );
}

export function formatLogCode(code, lang) {
  const safeCode = ALLOWED_LOG_CODES.includes(code) ? code : "unknown";
  return t(lang, `log.${safeCode}`);
}

export function formatNotice(code, lang) {
  if (!APP_NOTICE_CODES.includes(code)) return "";
  return t(lang, `notice.${code}`);
}

export function formatApiError(err, lang) {
  if (!err) return t(lang, "error.Unknown");
  const code = typeof err === "string" ? err : err.code;
  const details = Array.isArray(err.details) ? err.details : [];
  if (code === "ExternalFileRefs") {
    return t(lang, "error.ExternalFileRefs", {
      details: details.length ? details.join(", ") : "—",
    });
  }
  const safeCode = ERROR_CODES.includes(code) ? code : "Unknown";
  return t(lang, `error.${safeCode}`);
}

function formatNumber(value, decimals, lang) {
  const fixed = value.toFixed(decimals);
  return normalizeLang(lang) === "vi" ? fixed.replace(".", ",") : fixed;
}

export function formatRate(bps, lang) {
  if (bps === null || bps === undefined || !Number.isFinite(bps) || bps < 0) {
    return "—";
  }
  if (bps >= 1024 * 1024 * 1024) {
    return `${formatNumber(bps / (1024 * 1024 * 1024), 2, lang)} GB/s`;
  }
  if (bps >= 1024 * 1024) {
    return `${formatNumber(bps / (1024 * 1024), 2, lang)} MB/s`;
  }
  if (bps >= 1024) {
    const kb = bps / 1024;
    return `${formatNumber(kb, kb >= 100 ? 0 : 1, lang)} KB/s`;
  }
  return `${Math.round(bps)} B/s`;
}

export function formatBytes(bytes, lang) {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) {
    return "—";
  }
  if (bytes >= 1024 * 1024 * 1024) {
    return `${formatNumber(bytes / (1024 * 1024 * 1024), 2, lang)} GB`;
  }
  if (bytes >= 1024 * 1024) {
    return `${formatNumber(bytes / (1024 * 1024), 1, lang)} MB`;
  }
  if (bytes >= 1024) {
    return `${formatNumber(bytes / 1024, 1, lang)} KB`;
  }
  return `${Math.round(bytes)} B`;
}

export function formatUptime(sessionCreated, nowMs = Date.now()) {
  if (
    sessionCreated === null ||
    sessionCreated === undefined ||
    !Number.isFinite(sessionCreated) ||
    sessionCreated <= 0
  ) {
    return "—";
  }
  // OpenVPN 3 session_created is Unix seconds (handle ms defensively if > 1e12)
  const createdMs = sessionCreated > 1e12 ? sessionCreated : sessionCreated * 1000;
  const elapsedSec = Math.max(0, Math.floor((nowMs - createdMs) / 1000));
  const h = Math.floor(elapsedSec / 3600);
  const m = Math.floor((elapsedSec % 3600) / 60);
  const s = elapsedSec % 60;
  const pad = (n) => String(n).padStart(2, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}`;
}

export function formatLocalTime(timestampMs) {
  if (
    timestampMs === null ||
    timestampMs === undefined ||
    !Number.isFinite(timestampMs) ||
    timestampMs <= 0
  ) {
    return "—";
  }
  const d = new Date(timestampMs);
  if (Number.isNaN(d.getTime())) return "—";
  const pad = (n) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}
