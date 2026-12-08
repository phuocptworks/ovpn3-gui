"""
Lớp bọc OpenVPN 3 Linux qua D-Bus API.

Các sửa đổi chính so với bản cũ:
  - Cache dbus.SystemBus() thay vì mở bus mới mỗi lần gọi (bản cũ mở bus mới
    mỗi giây ngay trong GUI thread -> có thể treo cửa sổ).
  - list_sessions() đọc trạng thái THẬT của từng session (config_name,
    connected_to, status) thay vì hardcode {"active_vpn": "Connected"}.
  - disconnect() chỉ ngắt session của đúng profile được chỉ định, không
    ngắt bừa mọi session đang chạy.
  - Bỏ fallback "có session nào tồn tại nghĩa là đã kết nối" -> đây là nguồn
    gốc của việc app báo Connected khi tunnel chưa lên.
  - Timeout kết nối nâng từ 8 giây lên 90 giây, và đọc đúng StatusMinor.
  - Hỗ trợ 2FA / dynamic challenge qua UserInputQueue.
  - Thống kê traffic được lấy trong worker thread rồi đẩy về UI qua callback,
    GUI thread không còn gọi D-Bus.
"""

import os
import subprocess
import threading
import time

import dbus
import dbus.mainloop.glib

# PHẢI gọi TRƯỚC khi tạo bất kỳ SystemBus nào. Không có main loop thì
# add_signal_receiver() không nhận được signal, nghĩa là LogCallback của
# openvpn3 đăng ký xong nhưng không có dòng log nào chảy về.
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)

from gi.repository import GLib  # noqa: E402

from openvpn3 import (  # noqa: E402
    ConfigurationManager,
    Configuration,
    SessionManager,
    Session,
    StatusMajor,
    StatusMinor,
    ClientAttentionType,
    ClientAttentionGroup,
)

# Thời gian tối đa chờ tunnel lên (giây). Bản cũ chỉ 8 giây -> fail oan khi
# handshake chậm hoặc có xác thực 2 lớp.
CONNECT_TIMEOUT = 90.0

# Nhịp kiểm tra trạng thái trong lúc đang kết nối
CONNECT_POLL_INTERVAL = 0.25

# Nhịp lấy thống kê traffic khi đã kết nối
STATS_INTERVAL = 1.0

# Số vòng tối đa cung cấp credential trước khi bỏ cuộc
MAX_CREDENTIAL_ROUNDS = 8


# --- Quản lý D-Bus connection -------------------------------------------------

_bus = None
_bus_lock = threading.Lock()


def get_bus():
    """Trả về SystemBus đã cache. Mở lại nếu trước đó bị reset."""
    global _bus
    with _bus_lock:
        if _bus is None:
            _bus = dbus.SystemBus()
        return _bus


def reset_bus():
    """Bỏ bus đang cache, lần gọi sau sẽ mở kết nối mới."""
    global _bus
    with _bus_lock:
        _bus = None


# --- GLib main loop để nhận signal D-Bus --------------------------------------
#
# App chạy Qt event loop, không phải GLib. Signal Log của openvpn3 chỉ được
# dispatch khi có một GLib main loop đang chạy, nên phải dựng riêng một loop
# trong daemon thread. Loop này chỉ dùng cho D-Bus, không đụng gì tới Qt.

_glib_loop = None
_glib_thread = None
_glib_lock = threading.Lock()


def ensure_glib_loop():
    """Bảo đảm có GLib main loop đang chạy. Gọi nhiều lần vô hại."""
    global _glib_loop, _glib_thread

    with _glib_lock:
        if _glib_thread is not None and _glib_thread.is_alive():
            return True

        try:
            _glib_loop = GLib.MainLoop()
            _glib_thread = threading.Thread(
                target=_glib_loop.run, name="dbus-glib-loop", daemon=True
            )
            _glib_thread.start()
            return True
        except Exception as exc:
            print(f"[openvpn_wrapper] Không dựng được GLib main loop: {exc}")
            _glib_loop = None
            _glib_thread = None
            return False


# --- Giải mã log của openvpn3 -------------------------------------------------

# net.openvpn.v3.log gửi signal Log(group, category, message).
#
# Enum LogCategory của openvpn3 xếp theo mức độ TĂNG DẦN, không phải giảm dần.
# Kiểm chứng thực tế: dòng "Connected: user@host..." về với category = 4, và
# đó rõ ràng là INFO. Bản đầu em map ngược nên mọi dòng info bị gắn [WARN].
LOG_CATEGORY = {
    0: "",           # UNDEFINED
    1: "DEBUG",
    2: "",           # VERB2
    3: "",           # VERB1
    4: "",           # INFO — không cần prefix cho khỏi rối
    5: "WARN",
    6: "ERROR",
    7: "CRIT",
    8: "FATAL",
}

# Chỉ đặt nhãn cho group mà biết được nguồn thì có ích. Log của tunnel nằm ở
# CLIENT/BACKENDPROC, chiếm đa số, nên để trống cho gọn.
LOG_GROUP = {
    0: "",           # UNDEFINED
    1: "",           # MASTERPROC
    2: "CONFIG",     # CONFIGMGR
    3: "SESSION",    # SESSIONMGR
    4: "BACKEND",    # BACKENDSTART
    5: "",           # LOGGER
    6: "",           # BACKENDPROC
    7: "",           # CLIENT
    8: "NETCFG",     # NETCFG
}


def format_log_signal(*args):
    """
    Đổi signal Log của openvpn3 thành một dòng chữ.

    Chấp nhận số lượng tham số linh hoạt vì signature có thể khác giữa các
    phiên bản: (group, category, message) hoặc chỉ (message).
    """
    group = category = None
    message = ""

    if len(args) >= 3:
        try:
            group = int(args[0])
            category = int(args[1])
        except Exception:
            pass
        message = str(args[2])
    elif len(args) == 2:
        try:
            category = int(args[0])
        except Exception:
            pass
        message = str(args[1])
    elif len(args) == 1:
        message = str(args[0])

    message = message.strip()
    if not message:
        return ""

    # Giá trị lạ thì in hẳn con số ra, đừng im lặng bỏ qua — để lần sau gặp
    # enum mới là thấy ngay chứ không phải đoán.
    prefixes = []
    if group is not None:
        grp = LOG_GROUP.get(group, f"GRP{group}")
        if grp:
            prefixes.append(grp)
    if category is not None:
        cat = LOG_CATEGORY.get(category, f"CAT{category}")
        if cat:
            prefixes.append(cat)

    if prefixes:
        return f"[{'/'.join(prefixes)}] {message}"
    return message


def enum_name(value):
    """Lấy tên enum (CONN_CONNECTED...) một cách an toàn."""
    name = getattr(value, "name", None)
    if name:
        return str(name)
    text = str(value)
    return text.rsplit(".", 1)[-1] if "." in text else text


def is_compression_error(text):
    """
    Có phải lỗi do server đẩy cấu hình nén mà openvpn3 từ chối?

    openvpn3 chặn nén theo mặc định để phòng lỗ hổng VORACLE. Nhiều server
    OpenVPN 2.x cũ vẫn push comp-lzo xuống, khiến tunnel đã kết nối xong vẫn
    bị huỷ với thông báo "Compression Error".

    Cách chữa: đặt override allow-compression = asym (hoặc yes) cho profile.
    """
    if not text:
        return False
    lowered = str(text).lower()
    return "compression" in lowered and (
        "error" in lowered or "not allowed" in lowered
    )


# --- Tự động tương thích profile ---------------------------------------------
#
# Hai tầng:
#
#   1. DÒ TRƯỚC (pre-flight): đọc nội dung profile TRƯỚC khi kết nối, thấy
#      directive nén là đặt override luôn. Đây là tầng chính, vì nó tránh được
#      việc phải thử lại — mà thử lại nghĩa là người dùng phải nhập OTP LẦN
#      THỨ HAI (OTP dùng một lần, session cũ đã chết).
#
#   2. PHẢN ỨNG (reactive): server có thể push cấu hình mà profile không hề
#      khai báo. Lúc đó chỉ còn cách đọc lỗi rồi sửa và thử lại.

# Số lần thử lại tối đa cho tầng phản ứng
MAX_AUTO_COMPAT_RETRIES = 2

# Directive báo hiệu profile dùng nén
_COMPRESSION_DIRECTIVES = ("comp-lzo", "compress")


def _matches_compression(text):
    return "compression" in text and ("error" in text or "not allowed" in text)


def _matches_legacy_algo(text):
    return "legacy" in text or (
        ("algorithm" in text or "cipher" in text)
        and ("not supported" in text or "disabled" in text or "unsupported" in text)
    )


def _matches_weak_cert(text):
    return "certificate" in text and (
        "weak" in text or "too small" in text or "profile" in text
        or "sha1" in text or "md5" in text
    )


def _matches_tls_version(text):
    return "tls" in text and (
        "version" in text and ("too low" in text or "minimum" in text
                               or "not supported" in text)
    )


# (nhận diện, key override, giá trị, mô tả cho người dùng, có làm yếu bảo mật)
REACTIVE_COMPAT_RULES = (
    (_matches_compression, "allow-compression", "asym",
     "cho phép nhận dữ liệu nén từ server", False),
    (_matches_legacy_algo, "enable-legacy-algorithms", "true",
     "bật thuật toán mã hoá cũ", True),
    (_matches_weak_cert, "tls-cert-profile", "legacy",
     "chấp nhận certificate theo chuẩn cũ", True),
    (_matches_tls_version, "tls-version-min", "tls_1_0",
     "hạ mức TLS tối thiểu xuống 1.0", True),
)


def is_compression_error(text):
    """
    Có phải lỗi do server đẩy cấu hình nén mà openvpn3 từ chối?

    openvpn3 chặn nén theo mặc định để phòng lỗ hổng VORACLE. Nhiều server
    OpenVPN 2.x cũ vẫn push comp-lzo xuống, khiến tunnel đã kết nối xong vẫn
    bị huỷ với thông báo "Compression Error".
    """
    if not text:
        return False
    return _matches_compression(str(text).lower())


def classify_compat_error(text):
    """
    Lỗi này có override nào chữa được không?

    Trả về (key, value, mô tả, weakens_security) hoặc None.
    """
    if not text:
        return None
    lowered = str(text).lower()
    for matcher, key, value, label, weakens in REACTIVE_COMPAT_RULES:
        try:
            if matcher(lowered):
                return key, value, label, weakens
        except Exception:
            continue
    return None


def _is_gone(exc):
    """Session đã bị xoá khỏi D-Bus?"""
    text = str(exc)
    return (
        "Object does not exist" in text
        or "No such object" in text
        or "was not provided by any .service" in text
        or "UnknownMethod" in text
    )


class OpenVPN3Wrapper:
    # --- Danh sách profile ---------------------------------------------------

    @staticmethod
    def get_imported_configs():
        """Danh sách tên profile đã import vào openvpn3."""
        try:
            cm = ConfigurationManager(get_bus())
            names = []
            for cfg in cm.FetchAvailableConfigs():
                try:
                    name = str(cfg.GetConfigName())
                    if name:
                        names.append(name)
                except Exception:
                    continue
            if names:
                return names
        except Exception as exc:
            print(f"[openvpn_wrapper] Lỗi liệt kê config qua D-Bus: {exc}")
            reset_bus()

        # Dự phòng bằng CLI
        try:
            res = subprocess.run(
                ["openvpn3", "configs-list"],
                capture_output=True, text=True, timeout=15, check=False,
            )
        except Exception:
            return []

        if res.returncode != 0:
            return []

        names = []
        in_table = False
        for line in res.stdout.splitlines():
            if set(line.strip()) == {"-"} and line.strip():
                if not in_table:
                    in_table = True
                    continue
                break
            if in_table and line.strip():
                parts = line.split()
                if parts:
                    names.append(parts[0])
        return names

    @staticmethod
    def get_profile_details(config_name):
        """
        Đọc thông tin thật từ nội dung profile .ovpn.

        Bản cũ ghép chuỗi f"{profile}.openvpn.net" -> hostname hiển thị là bịa.
        """
        info = {
            "name": config_name,
            "host": "",
            "port": "",
            "proto": "",
            "static_challenge": False,
            "auth_user_pass": False,
        }
        if not config_name:
            return info

        text = ""
        try:
            bus = get_bus()
            cm = ConfigurationManager(bus)
            paths = cm.LookupConfigName(config_name)
            if paths:
                text = str(Configuration(bus, paths[0]).Fetch())
        except Exception:
            reset_bus()

        if not text:
            try:
                res = subprocess.run(
                    ["openvpn3", "config-dump", "--config", config_name],
                    capture_output=True, text=True, timeout=15, check=False,
                )
                if res.returncode == 0:
                    text = res.stdout
            except Exception:
                pass

        for raw in text.splitlines():
            line = raw.strip()
            if not line or line.startswith(("#", ";")):
                continue

            if line.startswith("remote ") and not info["host"]:
                parts = line.split()
                if len(parts) >= 2:
                    info["host"] = parts[1]
                if len(parts) >= 3 and parts[2].isdigit():
                    info["port"] = parts[2]
                if len(parts) >= 4:
                    info["proto"] = parts[3]
            elif line.startswith("port ") and not info["port"]:
                parts = line.split()
                if len(parts) >= 2:
                    info["port"] = parts[1]
            elif line.startswith(("proto ", "proto-force ")) and not info["proto"]:
                parts = line.split()
                if len(parts) >= 2:
                    info["proto"] = parts[1]
            elif line.startswith("static-challenge"):
                info["static_challenge"] = True
            elif line.startswith("auth-user-pass"):
                info["auth_user_pass"] = True

        return info

    @staticmethod
    def format_server(host, port="", proto=""):
        """Chuỗi hiển thị server, ví dụ 'udp://203.0.113.10:1194'."""
        if not host:
            return ""
        text = host
        if port:
            text = f"{text}:{port}"
        if proto:
            text = f"{proto.lower()}://{text}"
        return text

    # --- Session -------------------------------------------------------------

    @staticmethod
    def list_sessions():
        """
        Danh sách session đang chạy kèm trạng thái thật.

        Mỗi phần tử: dict với session, path, config_name, device, proto, host,
        port, major, minor, message, connected.
        """
        sessions = []
        try:
            sm = SessionManager(get_bus())
            available = sm.FetchAvailableSessions()
        except Exception as exc:
            print(f"[openvpn_wrapper] Lỗi lấy danh sách session: {exc}")
            reset_bus()
            return sessions

        for sess in available:
            entry = {
                "session": sess,
                "path": "",
                "config_name": "",
                "device": "",
                "proto": "",
                "host": "",
                "port": 0,
                "major": "",
                "minor": "",
                "message": "",
                "connected": False,
                "backend_pid": 0,
            }

            try:
                entry["path"] = str(sess.GetPath())
            except Exception:
                continue

            for key, prop in (("config_name", "config_name"),
                              ("device", "device_name")):
                try:
                    entry[key] = str(sess.GetProperty(prop))
                except Exception:
                    pass

            try:
                entry["backend_pid"] = int(sess.GetProperty("backend_pid"))
            except Exception:
                pass

            try:
                conn = sess.GetProperty("connected_to")
                entry["proto"] = str(conn[0])
                entry["host"] = str(conn[1])
                entry["port"] = int(conn[2])
            except Exception:
                pass

            try:
                status = sess.GetStatus()
                entry["major"] = enum_name(status.get("major"))
                entry["minor"] = enum_name(status.get("minor"))
                entry["message"] = str(status.get("message", ""))
                entry["connected"] = entry["minor"] == "CONN_CONNECTED"
            except Exception:
                pass

            sessions.append(entry)

        return sessions

    @staticmethod
    def find_session(config_name):
        """Session của đúng profile này, hoặc None."""
        if not config_name:
            return None
        for entry in OpenVPN3Wrapper.list_sessions():
            if entry["config_name"] == config_name:
                return entry
        return None

    @staticmethod
    def get_session_start_time(entry):
        """
        Thời điểm session bắt đầu (epoch), suy ra từ thời gian khởi động của
        process backend. Dùng khi app mở lên mà VPN đã kết nối từ trước, để
        đồng hồ uptime hiển thị đúng chứ không đếm lại từ 00:00:00.

        Trả về None nếu không xác định được.
        """
        pid = entry.get("backend_pid", 0)
        if not pid:
            return None
        try:
            # mtime của /proc/<pid> chính là thời điểm process được tạo
            return os.stat(f"/proc/{int(pid)}").st_mtime
        except Exception:
            return None

    @staticmethod
    def get_statistics_for(session):
        """(bytes_in, bytes_out) của một session object."""
        try:
            stats = session.GetStatistics()
            return int(stats.get("BYTES_IN", 0)), int(stats.get("BYTES_OUT", 0))
        except Exception:
            return 0, 0

    @staticmethod
    def get_session_device(session):
        """Tên interface tunnel (vd 'tun0') của một session object."""
        try:
            return str(session.GetProperty("device_name") or "")
        except Exception:
            return ""

    # --- Thao tác ------------------------------------------------------------

    @staticmethod
    def import_config(file_path, name=None):
        try:
            cmd = ["openvpn3", "config-import", "--config", file_path, "--persistent"]
            if name:
                cmd.extend(["--name", name])
            res = subprocess.run(
                cmd, capture_output=True, text=True, timeout=30, check=False
            )
            if res.returncode == 0:
                return True, "Import profile thành công."
            return False, (res.stderr or res.stdout or "Import thất bại.").strip()
        except Exception as exc:
            return False, str(exc)

    # --- Override cho profile ------------------------------------------------

    @staticmethod
    def get_config_overrides(config_name):
        """Các override đang đặt cho profile, dạng dict."""
        if not config_name:
            return {}
        try:
            bus = get_bus()
            cm = ConfigurationManager(bus)
            paths = cm.LookupConfigName(config_name)
            if not paths:
                return {}
            raw = Configuration(bus, paths[0]).GetOverrides()
            return {str(k): (bool(v) if isinstance(v, bool) else str(v))
                    for k, v in dict(raw).items()}
        except Exception:
            reset_bus()
            return {}

    @staticmethod
    def set_config_override(config_name, key, value):
        """
        Đặt một override cho profile. Dùng CLI vì kiểu dữ liệu của
        SetOverride qua D-Bus phải khớp chính xác (bool vs string), CLI tự lo.
        """
        if not config_name:
            return False, "Chưa chọn profile."
        try:
            res = subprocess.run(
                ["openvpn3", "config-manage", "--config", config_name,
                 f"--{key}", str(value)],
                capture_output=True, text=True, timeout=20, check=False,
            )
            if res.returncode == 0:
                return True, (res.stdout or "").strip() or f"Đã đặt {key}={value}."
            return False, (res.stderr or res.stdout or "Không đặt được.").strip()
        except Exception as exc:
            return False, str(exc)

    @staticmethod
    def profile_uses_compression(config_name):
        """
        Profile có khai báo nén không? Đọc nội dung profile trong openvpn3.

        Chỉ dò nén, KHÔNG dò thuật toán mã hoá: `cipher AES-256-CBC` vẫn được
        openvpn3 hỗ trợ bình thường (nhiều profile thực tế dùng nó và chạy tốt),
        nên đặt override legacy dựa vào đó là làm yếu bảo mật vô cớ.
        """
        details_text = ""
        try:
            bus = get_bus()
            cm = ConfigurationManager(bus)
            paths = cm.LookupConfigName(config_name)
            if paths:
                details_text = str(Configuration(bus, paths[0]).Fetch())
        except Exception:
            reset_bus()

        if not details_text:
            return False

        for raw in details_text.splitlines():
            line = raw.strip().lower()
            if not line or line.startswith(("#", ";")):
                continue
            first = line.split()[0] if line.split() else ""
            if first in _COMPRESSION_DIRECTIVES:
                return True
        return False

    @staticmethod
    def preflight_compat(config_name):
        """
        Đặt sẵn override cần thiết TRƯỚC khi kết nối.

        Trả về danh sách mô tả những gì đã đặt (rỗng nếu không cần gì).
        Không ghi đè override người dùng đã tự đặt.
        """
        if not config_name:
            return []

        applied = []
        existing = OpenVPN3Wrapper.get_config_overrides(config_name)

        if ("allow-compression" not in existing
                and OpenVPN3Wrapper.profile_uses_compression(config_name)):
            ok, message = OpenVPN3Wrapper.set_config_override(
                config_name, "allow-compression", "asym"
            )
            if ok:
                applied.append(
                    "allow-compression=asym (profile dùng nén, cho phép nhận "
                    "dữ liệu nén từ server)"
                )
            else:
                applied.append(f"KHÔNG đặt được allow-compression: {message}")

        return applied

    @staticmethod
    def remove_config(config_name):
        """
        Xoá một profile khỏi openvpn3. Chỉ xoá bản đã import trong openvpn3,
        KHÔNG xoá file .ovpn gốc trên đĩa.

        Trả về (ok, message).
        """
        if not config_name:
            return False, "Chưa chọn profile nào."

        # Chặn xoá profile đang có session chạy
        active = OpenVPN3Wrapper.find_session(config_name)
        if active:
            return False, (
                f"Profile '{config_name}' đang có session VPN "
                f"({active['minor']}). Hãy ngắt kết nối trước khi xoá."
            )

        try:
            bus = get_bus()
            cm = ConfigurationManager(bus)
            paths = cm.LookupConfigName(config_name)

            # openvpn3 cho phép nhiều profile trùng tên (import cùng tên nhiều
            # lần). Phải xoá HẾT, không chỉ bản đầu, nếu không danh sách vẫn
            # còn tên đó và người dùng tưởng xoá không được.
            removed = 0
            for path in paths:
                try:
                    Configuration(bus, path).Remove()
                    removed += 1
                except Exception as exc:
                    print(f"[openvpn_wrapper] Không xoá được {path}: {exc}")

            if removed:
                extra = f" ({removed} bản trùng tên)" if removed > 1 else ""
                return True, f"Đã xoá profile '{config_name}'{extra}."
        except Exception as exc:
            print(f"[openvpn_wrapper] Xoá qua D-Bus thất bại: {exc}")
            reset_bus()

        # Dự phòng bằng CLI
        try:
            res = subprocess.run(
                ["openvpn3", "config-remove", "--config", config_name, "--force"],
                capture_output=True, text=True, timeout=20, check=False,
            )
            if res.returncode == 0:
                return True, f"Đã xoá profile '{config_name}'."
            return False, (res.stderr or res.stdout or "Xoá thất bại.").strip()
        except Exception as exc:
            return False, str(exc)

    @staticmethod
    def disconnect(config_name=None):
        """
        Ngắt session. Nếu có config_name thì CHỈ ngắt session của profile đó.

        Bản cũ luôn ngắt mọi session đang chạy, kể cả VPN của profile khác.
        """
        closed = 0
        try:
            for entry in OpenVPN3Wrapper.list_sessions():
                if config_name and entry["config_name"] != config_name:
                    continue
                try:
                    entry["session"].Disconnect()
                    closed += 1
                except Exception as exc:
                    if not _is_gone(exc):
                        print(f"[openvpn_wrapper] Lỗi ngắt session: {exc}")
            return True, f"Đã ngắt {closed} session."
        except Exception as exc:
            reset_bus()
            return False, str(exc)


# --- Worker chung -------------------------------------------------------------

class _BaseWorker(threading.Thread):
    def __init__(self, token, log_callback=None, status_callback=None,
                 stats_callback=None, device_callback=None):
        super().__init__(daemon=True)
        self.token = token
        self.log_callback = log_callback
        self.status_callback = status_callback
        self.stats_callback = stats_callback
        self.device_callback = device_callback
        self.should_stop = False
        self._logged_session = None
        # Dòng ERROR/CRIT/FATAL gần nhất từ log gốc openvpn3. Dùng làm lý do
        # thất bại thay cho thông báo chung chung do app tự đoán.
        self.last_error_line = ""

    def log(self, text):
        if self.log_callback and text:
            self.log_callback(self.token, str(text))

    # --- Stream log gốc của openvpn3 -----------------------------------------

    def attach_log(self, session):
        """
        Đăng ký nhận log thật của openvpn3 cho session này.

        Module openvpn3 tự gọi LogForward(True) khi có LogCallback, nên chỉ
        cần bảo đảm GLib main loop đang chạy để signal được dispatch.
        """
        if session is None or self._logged_session is not None:
            return

        if not ensure_glib_loop():
            self.log("(không dựng được main loop, log của openvpn3 sẽ thiếu)")
            return

        def on_log(*args):
            if self.should_stop:
                return
            line = format_log_signal(*args)
            if not line:
                return
            if any(tag in line for tag in ("[ERROR]", "[CRIT]", "[FATAL]")):
                self.last_error_line = line
            self.log(line)

        try:
            session.LogCallback(on_log)
            self._logged_session = session
        except Exception as exc:
            self.log(f"(không bật được log của openvpn3: {exc})")

    def detach_log(self):
        if self._logged_session is None:
            return
        try:
            self._logged_session.LogCallback(None)
        except Exception:
            pass
        self._logged_session = None

    def set_status(self, status, detail=""):
        if self.status_callback:
            self.status_callback(self.token, status, detail)

    def push_stats(self, bytes_in, bytes_out):
        if self.stats_callback:
            self.stats_callback(self.token, bytes_in, bytes_out)

    def push_device(self, device):
        if self.device_callback and device:
            self.device_callback(self.token, str(device))

    def stop(self):
        self.should_stop = True

    def _monitor_connected(self, session):
        """
        Vòng lặp theo dõi session đã kết nối: lấy thống kê và phát hiện
        mất kết nối. Chạy trong worker thread nên không chặn UI.
        """
        while not self.should_stop:
            time.sleep(STATS_INTERVAL)
            if self.should_stop:
                return

            try:
                status = session.GetStatus()
            except Exception as exc:
                if _is_gone(exc):
                    self.log("[app] Session đã bị đóng từ bên ngoài.")
                    self.set_status("DISCONNECTED", "Session đã kết thúc")
                    return
                continue

            minor = enum_name(status.get("minor"))
            message = str(status.get("message", ""))

            if minor == "CONN_CONNECTED":
                bytes_in, bytes_out = OpenVPN3Wrapper.get_statistics_for(session)
                self.push_stats(bytes_in, bytes_out)
            elif minor in ("CONN_RECONNECTING", "CONN_RESUMING"):
                self.set_status("CONNECTING", message or "Đang kết nối lại...")
            elif minor == "CONN_PAUSED":
                self.set_status("CONNECTING", message or "Session đang tạm dừng")
            elif minor in ("CONN_DISCONNECTED", "CONN_DONE", "SESS_REMOVED"):
                self.set_status("DISCONNECTED", message or "Đã ngắt kết nối")
                return
            elif minor in ("CONN_FAILED", "CONN_AUTH_FAILED"):
                self.set_status("ERROR", message or "Kết nối thất bại")
                return


# --- Ngắt kết nối -------------------------------------------------------------

class VPNDisconnectWorker(_BaseWorker):
    def __init__(self, token, config_name, status_callback=None, log_callback=None):
        super().__init__(token, log_callback, status_callback)
        self.config_name = config_name

    def run(self):
        self.set_status("CONNECTING", "Đang ngắt kết nối...")
        target = self.config_name or "tất cả profile"
        self.log(f"[app] Đang ngắt session VPN ({target})...")

        ok, message = OpenVPN3Wrapper.disconnect(self.config_name)
        time.sleep(0.3)

        if ok:
            self.log(f"[app] {message}")
            self.set_status("DISCONNECTED", "Người dùng chủ động ngắt")
        else:
            self.log(f"[app] Ngắt kết nối thất bại: {message}")
            self.set_status("ERROR", message)


# --- Theo dõi session có sẵn (app vừa mở mà VPN đã chạy) ----------------------

class VPNMonitorWorker(_BaseWorker):
    """Gắn vào một session đang chạy để theo dõi và lấy thống kê."""

    def __init__(self, token, session_path, log_callback=None,
                 status_callback=None, stats_callback=None,
                 device_callback=None):
        super().__init__(token, log_callback, status_callback, stats_callback,
                         device_callback)
        self.session_path = session_path

    def run(self):
        try:
            session = Session(get_bus(), self.session_path)
        except Exception as exc:
            self.log(f"[app] Không gắn được vào session có sẵn: {exc}")
            self.set_status("DISCONNECTED", "Không đọc được session")
            return

        self.attach_log(session)
        self.push_device(OpenVPN3Wrapper.get_session_device(session))

        bytes_in, bytes_out = OpenVPN3Wrapper.get_statistics_for(session)
        self.push_stats(bytes_in, bytes_out)
        try:
            self._monitor_connected(session)
        finally:
            self.detach_log()


# --- Kết nối ------------------------------------------------------------------

class VPNConnectWorker(_BaseWorker):
    def __init__(self, token, config_name, username, password,
                 log_callback=None, status_callback=None, stats_callback=None,
                 challenge_callback=None, compat_callback=None,
                 auto_compat=True, device_callback=None, allow_weaken=False):
        super().__init__(token, log_callback, status_callback, stats_callback,
                         device_callback)
        self.config_name = config_name
        self.username = username
        self.password = password
        # challenge_callback(token, label, visible) -> str | None
        # Hàm này chặn worker thread cho tới khi UI trả về, dùng cho OTP/2FA.
        self.challenge_callback = challenge_callback
        # compat_callback(token, [mo_ta], co_lam_yeu_bao_mat) -> thông báo cho UI
        self.compat_callback = compat_callback
        self.auto_compat = auto_compat
        # Override làm yếu bảo mật (thuật toán cũ, cert legacy, TLS 1.0) chỉ
        # được tự đặt khi người dùng bật rõ ràng trong menu.
        self.allow_weaken = allow_weaken
        self.applied_fixes = set()
        self.session = None
        self._user_cancelled = False

    # --- Cung cấp credential / trả lời challenge -----------------------------

    def _ask_challenge(self, label, visible):
        if not self.challenge_callback:
            self.log(f"[app] Server yêu cầu '{label}' nhưng UI không hỗ trợ nhập.")
            return None
        self.set_status("CHALLENGE", label)
        self.log(f"[app] Server yêu cầu xác thực bổ sung: {label}")
        value = self.challenge_callback(self.token, label, visible)
        if value is None:
            self._user_cancelled = True
        return value

    def _fill_slot(self, slot, group):
        try:
            var_name = str(slot.GetVariableName()).lower()
        except Exception:
            var_name = ""
        try:
            label = str(slot.GetLabel()) or var_name or "Input"
        except Exception:
            label = var_name or "Input"
        try:
            masked = bool(slot.GetInputMask())
        except Exception:
            masked = False

        group_name = enum_name(group).upper()

        if "CHALLENGE" in group_name:
            value = self._ask_challenge(label, not masked)
        elif "user" in var_name:
            if self.username:
                value = self.username
                self.log(f"[app] Gửi Username: {self.username}")
            else:
                value = self._ask_challenge(label, True)
        elif "pass" in var_name:
            if self.password:
                value = self.password
                self.log("[app] Gửi Password: *****")
            else:
                value = self._ask_challenge(label, False)
        elif masked:
            if self.password:
                value = self.password
                self.log(f"[app] Gửi giá trị ẩn cho '{label}'")
            else:
                value = self._ask_challenge(label, False)
        else:
            if self.username:
                value = self.username
                self.log(f"[app] Gửi giá trị cho '{label}'")
            else:
                value = self._ask_challenge(label, True)

        if value is None:
            self.log(f"[app] Người dùng huỷ nhập '{label}'.")
            return False

        try:
            slot.ProvideInput(value)
            return True
        except Exception as exc:
            self.log(f"[app] Không gửi được input cho '{label}': {exc}")
            return False

    def _provide_pending_input(self):
        """Điền mọi slot đang chờ. Trả về số slot đã điền."""
        filled = 0

        try:
            type_groups = self.session.UserInputQueueGetTypeGroup()
        except Exception:
            type_groups = []

        for qtype, qgroup in type_groups:
            try:
                ids = self.session.UserInputQueueCheck(qtype, qgroup)
            except Exception:
                continue
            for qid in ids:
                if self.should_stop:
                    return filled
                try:
                    slot = self.session.UserInputQueueFetch(qtype, qgroup, qid)
                except Exception:
                    continue
                if self._fill_slot(slot, qgroup):
                    filled += 1

        if filled:
            return filled

        # Dự phòng: API cũ hơn chỉ có FetchUserInputSlots()
        try:
            for slot in self.session.FetchUserInputSlots():
                if self.should_stop:
                    break
                try:
                    _, group = slot.GetTypeGroup()
                except Exception:
                    group = ClientAttentionGroup.USER_PASSWORD
                if self._fill_slot(slot, group):
                    filled += 1
        except Exception:
            pass

        return filled

    # --- Luồng chính ---------------------------------------------------------

    def run(self):
        try:
            self._run_inner()
        except Exception as exc:
            self.log(f"[app] Ngoại lệ D-Bus: {exc}")
            if not self.should_stop:
                self.set_status("ERROR", str(exc))
            self._teardown()

    def _run_inner(self):
        """
        Vòng lặp thử kết nối kèm tự động tương thích.

        Lần đầu chạy pre-flight (đọc profile, đặt override cần thiết). Nếu vẫn
        fail vì lý do có override chữa được thì đặt override rồi thử lại.
        """
        if self.auto_compat:
            applied = OpenVPN3Wrapper.preflight_compat(self.config_name)
            for item in applied:
                self.log(f"[app] Tự điều chỉnh trước khi kết nối: {item}")
            if applied and self.compat_callback:
                self.compat_callback(self.token, applied, False)

        for attempt in range(1 + MAX_AUTO_COMPAT_RETRIES):
            outcome = self._attempt_connect()

            if outcome != "retry":
                return

            if self.should_stop:
                return

            self.log(
                f"[app] Thử kết nối lại (lần {attempt + 2}) sau khi điều chỉnh."
            )
            self.last_error_line = ""
            time.sleep(0.5)

        self.set_status(
            "ERROR",
            "Đã tự điều chỉnh nhưng vẫn không kết nối được. Xem log để biết lý do.",
        )

    def _decide_retry(self):
        """
        Fail rồi — có override nào chữa được không?

        Trả về True nếu đã đặt override và nên thử lại.
        """
        if not self.auto_compat or self.should_stop:
            return False

        rule = classify_compat_error(self.last_error_line)
        if rule is None:
            return False

        key, value, label, weakens = rule

        if weakens and not self.allow_weaken:
            self.log(
                f"[app] Server cần {key}={value} ({label}). Điều chỉnh này hạ "
                "mức bảo mật nên app không tự bật. Nếu tin server này, bật "
                "menu ☰ → Cho phép hạ bảo mật khi tương thích, rồi kết nối lại."
            )
            if self.compat_callback:
                self.compat_callback(
                    self.token, [f"cần {key}={value} ({label}), chưa được phép"], True
                )
            return False

        if key in self.applied_fixes:
            # Đã thử cách này rồi mà vẫn fail -> đừng lặp
            return False

        existing = OpenVPN3Wrapper.get_config_overrides(self.config_name)
        if key in existing and str(existing[key]).lower() == str(value).lower():
            self.applied_fixes.add(key)
            return False

        ok, message = OpenVPN3Wrapper.set_config_override(
            self.config_name, key, value
        )
        self.applied_fixes.add(key)

        if not ok:
            self.log(f"[app] Không đặt được {key}: {message}")
            return False

        note = f"{key}={value} ({label})"
        self.log(f"[app] Tự điều chỉnh: {note}")
        if weakens:
            self.log(
                "[app] LƯU Ý: điều chỉnh này hạ mức bảo mật để tương thích "
                "với server cũ."
            )
        if self.compat_callback:
            self.compat_callback(self.token, [note], weakens)

        # OTP dùng một lần, session cũ đã chết -> lần thử lại sẽ hỏi mã mới
        self.log(
            "[app] Nếu profile dùng OTP, lần thử lại sẽ cần mã mới."
        )
        return True

    def _attempt_connect(self):
        self.set_status("CONNECTING", "Đang dọn session cũ...")
        OpenVPN3Wrapper.disconnect(self.config_name)
        time.sleep(0.4)

        if self.should_stop:
            return "stopped"

        self.set_status("CONNECTING", "Đang tạo session OpenVPN 3...")

        bus = get_bus()
        cm = ConfigurationManager(bus)
        sm = SessionManager(bus)

        cfg_paths = cm.LookupConfigName(self.config_name)
        if not cfg_paths:
            self.set_status("ERROR", f"Không tìm thấy profile '{self.config_name}'.")
            return "failed"

        cfg = Configuration(bus, cfg_paths[0])
        self.session = sm.NewTunnel(cfg)
        self.log(f"[app] Session: {self.session.GetPath()}")

        # Bật stream log gốc của openvpn3 NGAY sau khi có session, để bắt được
        # cả các lỗi xảy ra trong lúc xác thực.
        self.attach_log(self.session)

        if self.should_stop:
            self._teardown()
            return "stopped"

        self._user_cancelled = False
        # Cung cấp credential tới khi session báo Ready
        self.set_status("CONNECTING", "Đang gửi thông tin đăng nhập...")
        for _ in range(MAX_CREDENTIAL_ROUNDS):
            if self.should_stop:
                self._teardown()
                return "stopped"
            try:
                self.session.Ready()
                break
            except dbus.exceptions.DBusException as exc:
                if _is_gone(exc):
                    self._wait_for_log()
                    self.set_status("ERROR", self._failure_reason(
                        "Session bị đóng khi đang xác thực."))
                    return "retry" if self._decide_retry() else "failed"
                if self._provide_pending_input() == 0:
                    self._teardown()
                    if self._user_cancelled:
                        self.set_status("DISCONNECTED", "Đã huỷ xác thực")
                        return "stopped"
                    self.set_status("ERROR", f"Thiếu thông tin đăng nhập: {exc}")
                    return "failed"
                time.sleep(0.2)
        else:
            self.set_status("ERROR", "Xác thực không hoàn tất sau nhiều lần thử.")
            self._teardown()
            return "failed"

        if self.should_stop:
            self._teardown()
            return "stopped"

        self.session.Connect()
        self.set_status("CONNECTING", "Đang thiết lập tunnel...")

        connected = self._wait_for_tunnel()

        if self.should_stop:
            self._teardown()
            self.set_status("DISCONNECTED", "Người dùng chủ động ngắt")
            return "stopped"

        if self._user_cancelled:
            self._teardown()
            self.set_status("DISCONNECTED", "Đã huỷ xác thực")
            return "stopped"

        if not connected:
            # _wait_for_tunnel đã set ERROR kèm lý do thật. Xem có override
            # nào chữa được không -> nếu có thì đặt rồi báo vòng ngoài thử lại.
            return "retry" if self._decide_retry() else "failed"

        self.log("[app] Tunnel đã kết nối.")
        self.push_device(OpenVPN3Wrapper.get_session_device(self.session))
        self.set_status("CONNECTED", "Tunnel VPN đang hoạt động")

        bytes_in, bytes_out = OpenVPN3Wrapper.get_statistics_for(self.session)
        self.push_stats(bytes_in, bytes_out)

        try:
            self._monitor_connected(self.session)
        finally:
            self.detach_log()

        return "done"

    def _failure_reason(self, fallback):
        """
        Lý do thất bại: ưu tiên dòng ERROR thật của openvpn3.

        Bản cũ luôn báo "Xác thực thất bại hoặc session bị đóng" — sai hoàn
        toàn trong trường hợp đã xác thực xong nhưng bị huỷ vì lỗi nén.
        """
        if self.last_error_line:
            # Bỏ tiền tố [.../ERROR] cho gọn khi hiện lên UI
            text = self.last_error_line
            if text.startswith("[") and "] " in text:
                text = text.split("] ", 1)[1]
            return text
        return fallback

    def _wait_for_log(self, seconds=0.35):
        """
        Chờ chút cho dòng log cuối kịp về.

        Log tới qua GLib thread, còn vòng lặp trạng thái chạy ở thread này.
        Khi session bị đóng, dòng ERROR giải thích nguyên nhân có thể đang
        trên đường về — chờ một nhịp rồi mới kết luận.
        """
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if self.last_error_line:
                return
            time.sleep(0.05)

    def _has_pending_input(self):
        """Có slot nào đang chờ người dùng nhập không (OTP, credential...)?"""
        try:
            for qtype, qgroup in self.session.UserInputQueueGetTypeGroup():
                if self.session.UserInputQueueCheck(qtype, qgroup):
                    return True
        except Exception:
            pass
        return False

    def _resume_after_input(self):
        """
        Tiếp tục kết nối sau khi đã cung cấp input.

        ĐÂY LÀ CHỖ BẢN CŨ SAI: nó gọi Connect() ngay sau ProvideInput().
        Flow đúng của openvpn3 là Ready() trước — Ready() báo backend đã nhận
        đủ thông tin — rồi mới Connect(). Gọi Connect() khi session chưa Ready
        thì lệnh bị bỏ qua, session treo tới khi hết timeout rồi rơi vào
        AUTH_FAILED. Đó là lý do nhập OTP xong vẫn không kết nối được.
        """
        try:
            self.session.Ready()
        except dbus.exceptions.DBusException as exc:
            if _is_gone(exc):
                return False
            # Vẫn còn thiếu thông tin: để vòng lặp ngoài xử lý tiếp
            self.log(f"[app] Backend chưa sẵn sàng: {str(exc)[:120]}")
            return True
        except Exception:
            return True

        try:
            self.session.Connect()
            return True
        except Exception as exc:
            if _is_gone(exc):
                return False
            self.log(f"[app] Connect() lỗi: {str(exc)[:120]}")
            return True

    def _wait_for_tunnel(self):
        """
        Chờ tunnel lên. Trả về True nếu StatusMinor thật sự là CONN_CONNECTED.

        Bản cũ có fallback "nếu tồn tại session nào thì coi như đã kết nối" ->
        báo Connected sai. Ở đây bỏ hẳn fallback đó.

        Log trạng thái không còn tự sinh ở đây nữa: log thật của openvpn3 đã
        được stream qua attach_log().
        """
        deadline = time.monotonic() + CONNECT_TIMEOUT
        poll_count = 0

        while time.monotonic() < deadline:
            if self.should_stop:
                return False

            try:
                status = self.session.GetStatus()
            except dbus.exceptions.DBusException as exc:
                if _is_gone(exc):
                    self._wait_for_log()
                    self.set_status("ERROR", self._failure_reason(
                        "Session bị đóng trước khi tunnel hoạt động."))
                    return False
                time.sleep(CONNECT_POLL_INTERVAL)
                continue
            except Exception:
                time.sleep(CONNECT_POLL_INTERVAL)
                continue

            minor = enum_name(status.get("minor"))
            message = str(status.get("message", ""))

            if minor == "CONN_CONNECTED":
                return True

            if minor == "CONN_AUTH_FAILED":
                self._wait_for_log()
                self.set_status("ERROR", self._failure_reason(
                    message or "Xác thực thất bại."))
                self._teardown()
                return False

            if minor in ("CONN_FAILED", "CONN_DISCONNECTED", "CONN_DONE"):
                self._wait_for_log()
                self.set_status("ERROR", self._failure_reason(
                    message or "Kết nối thất bại."))
                self._teardown()
                return False

            if minor == "SESS_AUTH_URL":
                self.set_status("CHALLENGE", message or "Cần xác thực qua trình duyệt")

            # Kiểm tra hàng đợi input mỗi 4 vòng (~1 giây), KHÔNG chỉ khi
            # StatusMinor báo challenge. Trạng thái SESS_AUTH_CHALLENGE có thể
            # xuất hiện và biến mất giữa hai lần poll, bản cũ bỏ lọt.
            poll_count += 1
            challenge_state = minor in (
                "SESS_AUTH_CHALLENGE", "SESS_AUTH_USERPASS", "CFG_REQUIRE_USER"
            )

            if challenge_state or poll_count % 4 == 0:
                if self._has_pending_input():
                    asked_at = time.monotonic()
                    provided = self._provide_pending_input()
                    waited = time.monotonic() - asked_at

                    # Thời gian người dùng ngồi gõ OTP không được tính vào
                    # timeout kết nối, nếu không thì gõ chậm là fail oan.
                    deadline += waited

                    if self.should_stop:
                        return False

                    if provided > 0:
                        self.set_status("CONNECTING", "Đang gửi mã xác thực...")
                        if not self._resume_after_input():
                            self.set_status("ERROR", "Session bị đóng khi xác thực.")
                            return False
                    else:
                        if not self._user_cancelled:
                            self.set_status("ERROR", "Người dùng huỷ nhập mã xác thực.")
                        self._teardown()
                        return False

            remaining = int(deadline - time.monotonic())
            self.set_status("CONNECTING", message or f"Đang kết nối... ({remaining}s)")
            time.sleep(CONNECT_POLL_INTERVAL)

        self.set_status(
            "ERROR",
            f"Hết thời gian chờ sau {int(CONNECT_TIMEOUT)} giây.",
        )
        self._teardown()
        return False

    # --- Dọn dẹp -------------------------------------------------------------

    def _teardown(self):
        self.detach_log()
        if not self.session:
            return
        try:
            self.session.Disconnect()
        except Exception:
            pass
        self.session = None

    def stop(self):
        self.should_stop = True
        self._teardown()
