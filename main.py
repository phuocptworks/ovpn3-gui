"""
openvpn3-gui — client OpenVPN 3 cho Linux (Qt Widgets).
"""

from pathlib import Path

import json
import os
import sys
import threading
import time

app_dir = os.path.dirname(os.path.abspath(__file__))
if app_dir not in sys.path:
    sys.path.insert(0, app_dir)

from i18n import tr, set_language, get_language, available_languages
from textutil import mask_usernames


def _ensure_lib_path():
    """
    Qt 6 (platform plugin xcb) cần libxcb-cursor.so.0, mà máy chưa cài
    libxcb-cursor0 hệ thống. Bản sao nằm trong thư mục lib/ của app.

    Bản cũ chỉ gán os.environ["LD_LIBRARY_PATH"] rồi import Qt ngay — cách đó
    KHÔNG có tác dụng, vì dynamic loader chỉ đọc LD_LIBRARY_PATH đúng một lần
    lúc process khởi động. Kết quả là plugin xcb của Qt 6 luôn load thất bại,
    app rơi xuống PyQt5/Qt 5.15 và không ai để ý.

    Cách đúng: set biến môi trường rồi exec lại chính process này một lần.
    """
    lib_dir = os.path.join(app_dir, "lib")
    if not os.path.isdir(lib_dir):
        return
    if os.environ.get("OPENVPN3_GUI_RELAUNCHED") == "1":
        return

    current = os.environ.get("LD_LIBRARY_PATH", "")
    if lib_dir in [p for p in current.split(":") if p]:
        return

    os.environ["LD_LIBRARY_PATH"] = f"{lib_dir}:{current}".rstrip(":")
    os.environ["OPENVPN3_GUI_RELAUNCHED"] = "1"
    try:
        os.execv(sys.executable, [sys.executable] + sys.argv)
    except Exception as exc:
        print(tr('startup.reexec_failed', p0=exc))


def _prefer_native_dialogs():
    """
    Dùng file chooser native của desktop thay vì QFileDialog mặc định của Qt.

    QFileDialog dựng bằng widget của Qt trông rất cũ ("Look in:", "Files of
    type:") và còn bị stylesheet của app cascade vào. PySide6 đã đóng kèm
    plugin platformtheme libqgtk3.so, nên trên GNOME chỉ cần set biến môi
    trường là có hộp thoại GTK thật: sidebar Recent/Home/Downloads, breadcrumb,
    ô lọc định dạng, và nó nhớ thư mục lần trước.

    Không set nếu người dùng đã tự chỉ định, và không set trên KDE (ở đó
    platformtheme kde/qt6ct mới là đúng).
    """
    if os.environ.get("QT_QPA_PLATFORMTHEME") or os.environ.get("QT_QPA_PLATFORM") in ("offscreen", "minimal"):
        return

    desktop = os.environ.get("XDG_CURRENT_DESKTOP", "").lower()
    if "kde" in desktop or "plasma" in desktop or "lxqt" in desktop:
        return

    os.environ["QT_QPA_PLATFORMTHEME"] = "gtk3"


_ensure_lib_path()
_prefer_native_dialogs()

if app_dir not in sys.path:
    sys.path.insert(0, app_dir)

from qt_compat import (  # noqa: E402
    QT_BINDING,
    Qt, QTimer, QObject, QSize, QRectF, Signal,
    QIcon, QFontDatabase, QPixmap, QColor, QPainter, QPen, QPainterPath, QAction,
    QTextCursor, QTextCharFormat, QKeySequence, QShortcut,
    QApplication, QMainWindow, QWidget, QVBoxLayout, QHBoxLayout, QLabel,
    QComboBox, QLineEdit, QPushButton, QCheckBox, QTextEdit, QFileDialog,
    QSystemTrayIcon, QMenu, QFrame, QDialog, QSizePolicy,
    QLocalServer, QLocalSocket,
    ALIGN_CENTER, ALIGN_LEFT, ALIGN_VCENTER, CURSOR_HAND, PEN_NONE, BRUSH_NONE,
    COLOR_TRANSPARENT, ECHO_NORMAL, ECHO_PASSWORD, RENDER_ANTIALIAS,
    TRAY_MSG_INFO, TRAY_MSG_WARN,
)

from config_store import ConfigStore, CONFIG_FILE  # noqa: E402
from openvpn_wrapper import (  # noqa: E402
    OpenVPN3Wrapper, VPNConnectWorker, VPNDisconnectWorker, VPNMonitorWorker,
)
from ui_widgets import (  # noqa: E402
    HeaderButton, TrafficGraphWidget, OfficialProfileCard, StatusIconWidget,
    BannerWidget, ThemedMessageDialog, AboutDialog, HelpDialog,
    CompressionDialog, ChallengeDialog,
    asset, format_rate, format_bytes,
    COLOR_BG, COLOR_CARD, COLOR_CARD_ALT, COLOR_BORDER, COLOR_TEXT,
    COLOR_TEXT_MUTED, COLOR_TEXT_DIM, COLOR_ORANGE, COLOR_ORANGE_DARK,
    COLOR_GREEN, COLOR_RED, COLOR_AMBER,
)

APP_NAME = "ovpn3 GUI"

# Nguồn sự thật duy nhất cho số phiên bản. packaging/build-deb.sh đọc
# chính dòng này để đặt Version trong file .deb, khỏi lệch hai chỗ.
APP_VERSION = "1.1.0"

# Phải khớp tên file .desktop (openvpn3-gui.desktop) để GNOME nhận đúng icon
# trên dock/taskbar. Qt dùng giá trị này làm WM_CLASS instance.
DESKTOP_FILE_NAME = "openvpn3-gui"

# Hiện trong hộp thoại About
CREDIT_TEXT = "github.com/phuocptworks/ovpn3-gui"

CHALLENGE_TIMEOUT = 180.0

# Khoá single-instance. Bấm launcher lần nữa sẽ đưa cửa sổ đang mở lên trước
# thay vì mở thêm một app thứ hai cùng theo dõi một session.
SINGLE_INSTANCE_KEY = f"openvpn3-gui-{os.getuid()}"

ICON_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)

TRAY_DOT_BY_STATE = {
    "CONNECTED": "#14BA52",
    "CONNECTING": "#E3A008",
    "CHALLENGE": "#E3A008",
    "RECONNECTING": "#E3A008",
    "ERROR": "#F85149",
    "DISCONNECTED": "#7A8699",
}
TRAY_ICON_SIZES = (16, 22, 24, 32, 48)

ACTIVE_STATES = ("CONNECTING", "CHALLENGE", "CONNECTED")
SESSION_WATCH_MS = 4000


def activate_running_instance():
    """
    True nếu đã có instance khác đang chạy (và đã yêu cầu nó hiện cửa sổ).
    """
    sock = QLocalSocket()
    sock.connectToServer(SINGLE_INSTANCE_KEY)
    if not sock.waitForConnected(500):
        return False
    sock.write(b"show")
    sock.waitForBytesWritten(500)
    sock.disconnectFromServer()
    return True


def load_app_icon():
    """QIcon đa kích thước cho cửa sổ và dock, dựng từ icon [•] của app."""
    icon = QIcon()
    icon_dir = os.path.join(app_dir, "assets", "app-icon")
    added = False
    for size in ICON_SIZES:
        path = os.path.join(icon_dir, f"openvpn3-gui-{size}.png")
        if os.path.exists(path):
            icon.addFile(path, QSize(size, size))
            added = True
    if not added:
        svg = os.path.join(icon_dir, "openvpn3-gui.svg")
        if os.path.exists(svg):
            icon.addFile(svg)
    return icon


class SignalBridge(QObject):
    """Cầu nối worker thread -> GUI thread."""

    log_signal = Signal(int, str)                       # token, text
    status_signal = Signal(int, str, str)               # token, status, detail
    stats_signal = Signal(int, int, int)                # token, bytes_in, bytes_out
    device_signal = Signal(int, str)                    # token, device_name
    challenge_signal = Signal(int, str, bool, object, object)
    compat_signal = Signal(int, object, bool)           # token, items, weakens
    sessions_signal = Signal(int, object)               # token lúc poll, entries


class MainWindow(QMainWindow):
    def __init__(self):
        super().__init__()
        self.setWindowTitle(APP_NAME)
        self.resize(440, 740)
        self.setMinimumSize(420, 660)
        self.setAcceptDrops(True)

        self.config_store = ConfigStore()
        self.worker = None
        self.monitor = None
        self.disconn_worker = None
        self.active_session_token = 0
        self.show_password = False

        self.state = "DISCONNECTED"
        self.session_started_at = None
        self._connected_profile = ""
        self._tunnel_device = ""
        self._current_details = {
            "host": "", "port": "", "proto": "",
            "static_challenge": False, "auth_user_pass": True,
        }
        self._manual_creds_override = False
        self._logs_collapsed = False
        self._tray_minimized_notified = False

        # Icon tray [•] được vẽ trực tiếp bằng QPainter, cache theo trạng thái
        self._tray_icon_cache = {}

        self._auto_compat = bool(
            self.config_store.get_setting("auto_compat", True)
        )
        self._allow_weak_compat = bool(
            self.config_store.get_setting("allow_weak_compat", False)
        )

        # Bộ đếm traffic, cập nhật từ worker thread qua signal
        self.prev_bytes_in = None
        self.prev_bytes_out = None
        self.prev_sample_time = None
        self.last_stats_at = None

        self.signals = SignalBridge()
        self.signals.log_signal.connect(self.append_log)
        self.signals.status_signal.connect(self.update_status_ui)
        self.signals.stats_signal.connect(self.on_stats)
        self.signals.device_signal.connect(self.on_device_ready)
        self.signals.challenge_signal.connect(self.on_challenge_requested)
        self.signals.compat_signal.connect(self.on_compat_applied)
        self.signals.sessions_signal.connect(self._on_sessions_polled)

        # Timer chỉ chạy đồng hồ và nhãn "x giây trước" — không gọi D-Bus
        self.tick_timer = QTimer(self)
        self.tick_timer.timeout.connect(self._tick)

        self._init_ui()
        self._setup_shortcuts()
        self._setup_tray()
        self._setup_single_instance()
        self._load_profiles()
        self._warn_if_no_keyring()
        self._adopt_existing_session()

        # Phát hiện session bật từ ngoài app (terminal, script) khi app đang
        # rảnh. D-Bus chạy trong thread riêng để không chặn UI.
        self._session_poll_busy = False
        self._reported_unknown_sessions = set()
        self.session_watch_timer = QTimer(self)
        self.session_watch_timer.setInterval(SESSION_WATCH_MS)
        self.session_watch_timer.timeout.connect(self._poll_external_sessions)
        self.session_watch_timer.start()

        # Không để focus rơi vào ô nhập text: cửa sổ mới mở hay giành focus,
        # và một phím Enter vô tình không được phép tác động tới kết nối.
        self.profile_combo.setFocus()

    def _setup_single_instance(self):
        # Dọn socket mồ côi còn lại sau khi app bị kill
        QLocalServer.removeServer(SINGLE_INSTANCE_KEY)
        self._ipc_server = QLocalServer(self)
        self._ipc_server.newConnection.connect(self._on_ipc_request)
        if not self._ipc_server.listen(SINGLE_INSTANCE_KEY):
            print(tr('startup.socket_failed', p0=self._ipc_server.errorString()))

    def _on_ipc_request(self):
        conn = self._ipc_server.nextPendingConnection()
        if conn is None:
            return
        conn.readyRead.connect(conn.readAll)
        conn.disconnected.connect(conn.deleteLater)
        self._show_window()

    # --- Dựng UI -------------------------------------------------------------

    def _init_ui(self):
        self.setStyleSheet(f"""
            QMainWindow {{ background-color: {COLOR_BG}; }}
            QWidget {{
                color: {COLOR_TEXT};
                font-family: 'Inter', 'Segoe UI', 'Ubuntu', sans-serif;
            }}
            QLabel {{ font-size: 13px; background: transparent; }}
            QComboBox {{
                background-color: {COLOR_CARD};
                border: 1px solid {COLOR_BORDER};
                border-radius: 10px;
                padding: 8px 12px;
                font-size: 13px;
                color: {COLOR_TEXT};
            }}
            QComboBox:hover:enabled {{ border-color: {COLOR_ORANGE}; }}
            QComboBox:disabled {{
                background-color: #131924;
                border-color: #232B39;
                color: {COLOR_TEXT_DIM};
            }}
            QComboBox::drop-down {{ border: none; width: 24px; }}
            QComboBox QAbstractItemView {{
                background-color: {COLOR_CARD};
                border: 1px solid {COLOR_BORDER};
                selection-background-color: {COLOR_ORANGE};
                color: {COLOR_TEXT};
            }}
            QLineEdit {{
                background-color: {COLOR_CARD};
                border: 1px solid {COLOR_BORDER};
                border-radius: 10px;
                padding: 8px 12px;
                font-size: 13px;
                color: {COLOR_TEXT};
            }}
            QLineEdit:focus {{ border: 1px solid {COLOR_ORANGE}; }}
            QLineEdit[invalid="true"] {{ border: 1px solid {COLOR_RED}; }}
            QLineEdit:disabled {{
                background-color: #131924;
                border-color: #232B39;
                color: {COLOR_TEXT_DIM};
            }}
            QPushButton {{
                background-color: {COLOR_CARD};
                border: 1px solid {COLOR_BORDER};
                border-radius: 10px;
                padding: 8px 12px;
                font-weight: bold;
                color: {COLOR_TEXT};
            }}
            QPushButton:hover:enabled {{
                background-color: #252F42;
                border-color: #4A5568;
            }}
            QPushButton:disabled {{
                background-color: #141A25;
                border-color: #222B3A;
                color: {COLOR_TEXT_DIM};
            }}
            QPushButton#MainActionBtn {{
                background-color: {COLOR_ORANGE};
                border: none;
                border-radius: 12px;
                padding: 0px 16px;
                font-size: 15px;
                font-weight: bold;
                color: #FFFFFF;
                min-height: 46px;
            }}
            QPushButton#MainActionBtn:hover:enabled {{ background-color: {COLOR_ORANGE_DARK}; }}
            QPushButton#MainActionBtn:disabled {{
                background-color: #3A2A20;
                color: #8A7566;
            }}
            QPushButton#MainActionBtn[connected="true"] {{
                background-color: #252F42;
                border: 1px solid #374151;
                color: {COLOR_TEXT};
            }}
            QPushButton#MainActionBtn[connected="true"]:hover {{
                background-color: #374151;
                border-color: #4B5563;
            }}
            QCheckBox {{ font-size: 12px; color: {COLOR_TEXT_MUTED}; }}
            QCheckBox:disabled {{ color: {COLOR_TEXT_DIM}; }}
            QCheckBox::indicator {{
                width: 16px; height: 16px;
                border-radius: 4px;
                border: 1px solid #4B5563;
                background-color: {COLOR_CARD};
            }}
            QCheckBox::indicator:checked {{
                background-color: {COLOR_ORANGE};
                border-color: {COLOR_ORANGE};
            }}
            QTextEdit {{
                background-color: #050811;
                border: 1px solid {COLOR_CARD};
                border-radius: 10px;
                padding: 6px 8px;
                font-family: 'JetBrains Mono', 'Consolas', 'Ubuntu Mono', monospace;
                font-size: 11px;
                color: #7DD3FC;
            }}
            QTextEdit QScrollBar:vertical, QScrollBar:vertical {{
                background: transparent;
                width: 8px;
                margin: 4px 2px 4px 0px;
            }}
            QTextEdit QScrollBar::handle:vertical, QScrollBar::handle:vertical {{
                background: {COLOR_BORDER};
                min-height: 24px;
                border-radius: 4px;
            }}
            QTextEdit QScrollBar::handle:vertical:hover, QScrollBar::handle:vertical:hover {{
                background: #4A5568;
            }}
            QTextEdit QScrollBar::add-line:vertical, QTextEdit QScrollBar::sub-line:vertical,
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{
                height: 0px;
            }}
            QTextEdit QScrollBar::add-page:vertical, QTextEdit QScrollBar::sub-page:vertical,
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{
                background: none;
            }}
            QScrollBar:horizontal {{ height: 0px; }}
        """)

        container = QWidget()
        container.setObjectName("RootContainer")
        container.setStyleSheet(
            f"#RootContainer {{ background-color: {COLOR_BG}; }}"
        )
        main_layout = QVBoxLayout(container)
        main_layout.setContentsMargins(16, 12, 16, 10)
        main_layout.setSpacing(10)

        # --- Header ---
        header_layout = QHBoxLayout()
        header_layout.setContentsMargins(0, 0, 0, 0)

        self.menu_btn = HeaderButton(text="≡", icon_path=asset("menu.svg"))
        self.menu_btn.setToolTip(tr("menu.title"))
        self.menu_btn.clicked.connect(self._show_main_menu)

        self.help_btn = HeaderButton(text="?", icon_path=asset("help.svg"))
        self.help_btn.setToolTip(tr('help.title'))
        self.help_btn.clicked.connect(self._show_help)

        header_layout.addWidget(self.menu_btn)
        header_layout.addStretch()

        logo = asset("app-icon/openvpn3-gui.svg")
        if logo:
            brand_lbl = QLabel()
            brand_lbl.setPixmap(QIcon(logo).pixmap(26, 26))
            header_layout.addWidget(brand_lbl)

        header_layout.addStretch()
        header_layout.addWidget(self.help_btn)
        main_layout.addLayout(header_layout)

        # --- Banner thông báo có nút đóng ---
        self.banner = BannerWidget()
        self.banner.close_btn.clicked.connect(self._sync_minimum_height)
        main_layout.addWidget(self.banner)

        # --- Trạng thái ---
        status_block = QVBoxLayout()
        status_block.setSpacing(2)
        status_block.setContentsMargins(0, 0, 0, 0)

        self.status_title = QLabel(tr("status.disconnected"))
        self.status_title.setAlignment(ALIGN_CENTER)
        self.status_title.setStyleSheet(
            f"font-size: 18px; font-weight: bold; color: {COLOR_TEXT_MUTED};"
        )

        self.uptime_label = QLabel(tr('status.ready'))
        self.uptime_label.setAlignment(ALIGN_CENTER)
        self.uptime_label.setWordWrap(True)
        self.uptime_label.setStyleSheet(
            f"font-size: 13px; color: {COLOR_TEXT_DIM}; font-weight: 600;"
        )

        status_block.addWidget(self.status_title)
        status_block.addWidget(self.uptime_label)
        main_layout.addLayout(status_block)

        # --- Card chính ---
        self.profile_card = OfficialProfileCard()
        card_layout = QVBoxLayout(self.profile_card)
        card_layout.setContentsMargins(16, 14, 16, 14)
        card_layout.setSpacing(10)

        prof_header = QHBoxLayout()
        prof_header.setSpacing(12)

        self.status_icon = StatusIconWidget()

        prof_text = QVBoxLayout()
        prof_text.setSpacing(3)
        prof_text.setContentsMargins(0, 0, 0, 0)

        self.prof_name_lbl = QLabel("—")
        self.prof_name_lbl.setStyleSheet(
            "font-size: 17px; font-weight: bold; color: #FFFFFF;"
        )
        self.prof_name_lbl.setMinimumHeight(22)

        self.prof_host_lbl = QLabel(tr('profile.none'))
        self.prof_host_lbl.setStyleSheet(
            f"font-size: 12px; color: {COLOR_TEXT_MUTED};"
        )
        self.prof_host_lbl.setMinimumHeight(16)

        # Hàng badge metadata gọn (UDP 1194, OTP, Cert-only, tun0...)
        self.meta_row = QHBoxLayout()
        self.meta_row.setContentsMargins(0, 2, 0, 0)
        self.meta_row.setSpacing(6)
        self.proto_badge = self._make_badge("", "#1E293B", COLOR_TEXT_MUTED)
        self.auth_badge = self._make_badge("", "#2B1E12", COLOR_ORANGE)
        self.device_badge = self._make_badge("", "#102820", COLOR_GREEN)
        self.meta_row.addWidget(self.proto_badge)
        self.meta_row.addWidget(self.auth_badge)
        self.meta_row.addWidget(self.device_badge)
        self.meta_row.addStretch()

        prof_text.addWidget(self.prof_name_lbl)
        prof_text.addWidget(self.prof_host_lbl)
        prof_text.addLayout(self.meta_row)

        prof_header.addWidget(self.status_icon)
        prof_header.addLayout(prof_text, 1)
        card_layout.addLayout(prof_header)

        self.action_btn = QPushButton(tr("button.connect"))
        self.action_btn.setObjectName("MainActionBtn")
        self.action_btn.setMinimumHeight(46)
        self.action_btn.setCursor(CURSOR_HAND)
        self.action_btn.clicked.connect(self._on_action_btn_clicked)
        card_layout.addWidget(self.action_btn)

        # Callout lỗi kết nối (chỉ hiện khi ERROR, không đè form user/pass)
        self.error_callout = QFrame()
        self.error_callout.setObjectName("ErrorCallout")
        self.error_callout.setStyleSheet(f"""
            #ErrorCallout {{
                background-color: #25151C;
                border: 1px solid #5B2330;
                border-left: 3px solid {COLOR_RED};
                border-radius: 8px;
            }}
        """)
        err_layout = QHBoxLayout(self.error_callout)
        err_layout.setContentsMargins(10, 8, 8, 8)
        err_layout.setSpacing(8)

        self.error_detail_lbl = QLabel("")
        self.error_detail_lbl.setWordWrap(True)
        self.error_detail_lbl.setStyleSheet(
            "font-size: 12px; color: #FCA5A5; font-weight: 500;"
        )

        self.view_log_link = QPushButton(tr("logs.view"))
        self.view_log_link.setCursor(CURSOR_HAND)
        self.view_log_link.setStyleSheet(
            f"background: transparent; border: none; padding: 2px 6px;"
            f"font-size: 11px; font-weight: bold; color: {COLOR_ORANGE};"
        )
        self.view_log_link.clicked.connect(self._focus_logs)

        err_layout.addWidget(self.error_detail_lbl, 1)
        err_layout.addWidget(self.view_log_link, 0, ALIGN_VCENTER)
        self.error_callout.setVisible(False)
        card_layout.addWidget(self.error_callout)

        # Cụm đồ thị & tốc độ (chỉ hiện khi CONNECTED để tránh trống/đè layout)
        self.graph_container = QWidget()
        graph_layout = QVBoxLayout(self.graph_container)
        graph_layout.setContentsMargins(0, 2, 0, 0)
        graph_layout.setSpacing(6)

        self.graph_widget = TrafficGraphWidget()
        graph_layout.addWidget(self.graph_widget)

        speeds_row = QHBoxLayout()
        speeds_row.setSpacing(10)

        dl_icon = QLabel()
        dl_svg = asset("download.svg")
        if dl_svg:
            dl_icon.setPixmap(QIcon(dl_svg).pixmap(14, 14))
        else:
            dl_icon.setText("↓")
            dl_icon.setStyleSheet(f"color: {COLOR_GREEN}; font-weight: bold;")

        self.dl_speed_lbl = QLabel(tr("traffic.rate_bytes", value=0))
        self.dl_speed_lbl.setStyleSheet(
            f"font-size: 13px; color: {COLOR_GREEN}; font-weight: bold;"
        )

        ul_icon = QLabel()
        ul_svg = asset("upload.svg")
        if ul_svg:
            ul_icon.setPixmap(QIcon(ul_svg).pixmap(14, 14))
        else:
            ul_icon.setText("↑")
            ul_icon.setStyleSheet(f"color: {COLOR_ORANGE}; font-weight: bold;")

        self.ul_speed_lbl = QLabel(tr("traffic.rate_bytes", value=0))
        self.ul_speed_lbl.setStyleSheet(
            f"font-size: 13px; color: {COLOR_ORANGE}; font-weight: bold;"
        )

        self.freshness_lbl = QLabel("")
        self.freshness_lbl.setStyleSheet(f"font-size: 11px; color: {COLOR_TEXT_DIM};")

        speeds_row.addWidget(dl_icon)
        speeds_row.addWidget(self.dl_speed_lbl)
        speeds_row.addSpacing(4)
        speeds_row.addWidget(ul_icon)
        speeds_row.addWidget(self.ul_speed_lbl)
        speeds_row.addStretch()
        speeds_row.addWidget(self.freshness_lbl)
        graph_layout.addLayout(speeds_row)

        self.total_bytes_lbl = QLabel("")
        self.total_bytes_lbl.setStyleSheet(
            f"font-size: 11px; color: {COLOR_TEXT_DIM};"
        )
        graph_layout.addWidget(self.total_bytes_lbl)

        self.graph_container.setVisible(False)
        card_layout.addWidget(self.graph_container)

        main_layout.addWidget(self.profile_card)

        # --- Khu vực profile + credential ---
        drawer = QFrame()
        drawer.setObjectName("SettingsDrawer")
        drawer.setSizePolicy(
            QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Minimum
        )
        drawer.setStyleSheet(f"""
            #SettingsDrawer {{
                background-color: {COLOR_CARD};
                border-radius: 16px;
                border: 1px solid {COLOR_BORDER};
            }}
        """)
        drawer_layout = QVBoxLayout(drawer)
        drawer_layout.setContentsMargins(14, 10, 14, 10)
        drawer_layout.setSpacing(8)

        p_row = QHBoxLayout()
        p_lbl = QLabel(tr("profile.label"))
        p_lbl.setStyleSheet(
            f"font-size: 13px; font-weight: bold; color: {COLOR_TEXT_MUTED};"
        )
        self.profile_combo = QComboBox()
        self.profile_combo.setFixedHeight(38)
        self.profile_combo.currentIndexChanged.connect(self._on_profile_changed)

        self.import_btn = QPushButton(tr("profile.import_button"))
        self.import_btn.setFixedHeight(38)
        self.import_btn.setCursor(CURSOR_HAND)
        self.import_btn.setStyleSheet(f"""
            QPushButton {{
                background-color: {COLOR_ORANGE};
                border: none; border-radius: 8px;
                padding: 6px 14px; font-size: 13px;
                font-weight: bold; color: #FFFFFF;
            }}
            QPushButton:hover:enabled {{ background-color: {COLOR_ORANGE_DARK}; }}
            QPushButton:disabled {{
                background-color: #3A2A20;
                color: #8A7566;
            }}
        """)
        self.import_btn.clicked.connect(self._import_profile)

        p_row.addWidget(p_lbl)
        p_row.addWidget(self.profile_combo, 1)
        p_row.addWidget(self.import_btn)
        drawer_layout.addLayout(p_row)

        # Form nhập tài khoản (ẩn khi đang kết nối hoặc profile cert-only)
        self.cred_form_widget = QWidget()
        cred_form_layout = QVBoxLayout(self.cred_form_widget)
        cred_form_layout.setContentsMargins(0, 0, 0, 0)
        cred_form_layout.setSpacing(8)

        self.user_input = QLineEdit()
        self.user_input.setFixedHeight(38)
        self.user_input.setPlaceholderText(tr("credentials.username"))
        self.user_input.textChanged.connect(self._clear_validation_error)

        pass_row = QHBoxLayout()
        pass_row.setSpacing(8)
        self.pass_input = QLineEdit()
        self.pass_input.setFixedHeight(38)
        self.pass_input.setPlaceholderText(tr("credentials.password"))
        self.pass_input.setEchoMode(ECHO_PASSWORD)
        self.pass_input.textChanged.connect(self._clear_validation_error)
        # KHÔNG nối vào _on_action_btn_clicked: Enter chỉ để kết nối, không ngắt.
        self.pass_input.returnPressed.connect(self._on_password_return)

        self.eye_btn = QPushButton()
        self.eye_btn.setFixedSize(38, 38)
        self.eye_btn.setCursor(CURSOR_HAND)
        self.eye_btn.setToolTip(tr('credentials.toggle_password'))
        self.eye_btn.clicked.connect(self._toggle_password_visibility)
        self._refresh_eye_icon()

        pass_row.addWidget(self.pass_input)
        pass_row.addWidget(self.eye_btn)

        self.error_msg_lbl = QLabel("")
        self.error_msg_lbl.setWordWrap(True)
        self.error_msg_lbl.setStyleSheet(
            f"font-size: 12px; color: {COLOR_RED}; font-weight: bold;"
        )
        self.error_msg_lbl.setVisible(False)

        self.remember_cb = QCheckBox(tr('credentials.remember'))
        self.remember_cb.setChecked(True)

        cred_form_layout.addWidget(self.user_input)
        cred_form_layout.addLayout(pass_row)
        cred_form_layout.addWidget(self.error_msg_lbl)
        cred_form_layout.addWidget(self.remember_cb)
        drawer_layout.addWidget(self.cred_form_widget)

        # Dòng thông báo cho profile cert-only (không có auth-user-pass)
        self.cert_only_widget = QWidget()
        cert_layout = QHBoxLayout(self.cert_only_widget)
        cert_layout.setContentsMargins(2, 2, 2, 2)
        cert_layout.setSpacing(8)
        cert_lbl = QLabel(tr('credentials.cert_only'))
        cert_lbl.setStyleSheet(f"font-size: 12px; color: {COLOR_TEXT_MUTED};")
        self.manual_cred_btn = QPushButton(tr('credentials.enter'))
        self.manual_cred_btn.setCursor(CURSOR_HAND)
        self.manual_cred_btn.setStyleSheet(
            f"background: transparent; border: none; padding: 2px 4px;"
            f"font-size: 12px; font-weight: bold; color: {COLOR_ORANGE};"
        )
        self.manual_cred_btn.clicked.connect(self._enable_manual_creds)
        cert_layout.addWidget(cert_lbl, 1)
        cert_layout.addWidget(self.manual_cred_btn)
        self.cert_only_widget.setVisible(False)
        drawer_layout.addWidget(self.cert_only_widget)

        # Dòng tóm tắt gọn khi đang CONNECTING / CHALLENGE / CONNECTED
        self.cred_summary_widget = QWidget()
        sum_layout = QHBoxLayout(self.cred_summary_widget)
        sum_layout.setContentsMargins(2, 2, 2, 0)
        sum_layout.setSpacing(8)
        self.cred_summary_lbl = QLabel("")
        self.cred_summary_lbl.setStyleSheet(
            f"font-size: 12px; color: {COLOR_TEXT_MUTED};"
        )
        self.cred_lock_badge = self._make_badge(
            tr('credentials.locked'), COLOR_CARD_ALT, COLOR_TEXT_DIM
        )
        self.cred_lock_badge.setVisible(True)
        sum_layout.addWidget(self.cred_summary_lbl, 1)
        sum_layout.addWidget(self.cred_lock_badge)
        self.cred_summary_widget.setVisible(False)
        drawer_layout.addWidget(self.cred_summary_widget)

        main_layout.addWidget(drawer)

        # --- Log ---
        log_header = QHBoxLayout()
        log_header.setSpacing(6)
        self.log_toggle_btn = QPushButton(tr("logs.heading", arrow="▾"))
        self.log_toggle_btn.setCursor(CURSOR_HAND)
        self.log_toggle_btn.setToolTip(tr('logs.toggle'))
        self.log_toggle_btn.setStyleSheet(
            f"background: transparent; border: none; padding: 2px 0px;"
            f"font-size: 11px; font-weight: bold; color: {COLOR_TEXT_DIM};"
            "letter-spacing: 1px; text-align: left;"
        )
        self.log_toggle_btn.clicked.connect(self._toggle_logs)

        self.copy_log_btn = QPushButton(tr("button.copy"))
        self.copy_log_btn.setFixedHeight(24)
        self.copy_log_btn.setCursor(CURSOR_HAND)
        self.copy_log_btn.setStyleSheet(
            f"font-size: 11px; padding: 2px 10px;"
            f"background-color: {COLOR_CARD}; border: 1px solid {COLOR_BORDER};"
        )
        self.copy_log_btn.clicked.connect(self._copy_logs)

        clear_log_btn = QPushButton(tr("button.clear"))
        clear_log_btn.setFixedHeight(24)
        clear_log_btn.setCursor(CURSOR_HAND)
        clear_log_btn.setStyleSheet(
            f"font-size: 11px; padding: 2px 10px;"
            f"background-color: {COLOR_CARD}; border: 1px solid {COLOR_BORDER};"
        )
        clear_log_btn.clicked.connect(lambda: self.log_text.clear())

        log_header.addWidget(self.log_toggle_btn)
        log_header.addStretch()
        log_header.addWidget(self.copy_log_btn)
        log_header.addWidget(clear_log_btn)
        main_layout.addLayout(log_header)

        self.log_text = QTextEdit()
        self.log_text.setReadOnly(True)
        self.log_text.setMinimumHeight(60)
        self.log_text.setSizePolicy(
            QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding
        )
        main_layout.addWidget(self.log_text, 1)

        self.setCentralWidget(container)

    @staticmethod
    def _make_badge(text, bg, fg):
        lbl = QLabel(text)
        lbl.setStyleSheet(
            f"background-color: {bg}; color: {fg}; border-radius: 5px;"
            "padding: 2px 7px; font-size: 10px; font-weight: bold;"
        )
        lbl.setVisible(False)
        return lbl

    def _setup_shortcuts(self):
        bindings = (
            ("Ctrl+I", self._import_profile_if_idle),
            ("Ctrl+R", self._reload_profiles_if_idle),
            ("Ctrl+Shift+C", self._copy_logs),
            ("Ctrl+L", self._toggle_logs),
            ("Ctrl+Q", self._quit_app),
        )
        self._shortcuts = []
        for seq, handler in bindings:
            sc = QShortcut(QKeySequence(seq), self)
            sc.activated.connect(handler)
            self._shortcuts.append(sc)

    # --- Kéo thả file .ovpn --------------------------------------------------

    def dragEnterEvent(self, event):
        if self.state in ACTIVE_STATES:
            event.ignore()
            return
        urls = event.mimeData().urls() if event.mimeData().hasUrls() else []
        if any(u.toLocalFile().lower().endswith(".ovpn") for u in urls):
            event.acceptProposedAction()
            return
        event.ignore()

    def dropEvent(self, event):
        if self.state in ACTIVE_STATES:
            return
        urls = event.mimeData().urls() if event.mimeData().hasUrls() else []
        ovpn_paths = [
            u.toLocalFile() for u in urls
            if u.toLocalFile().lower().endswith(".ovpn")
        ]
        if not ovpn_paths:
            return
        for path in ovpn_paths:
            self._import_ovpn_path(path)
        event.acceptProposedAction()

    # --- Menu / Help ---------------------------------------------------------

    def _show_main_menu(self):
        menu = QMenu(self)
        menu.setStyleSheet(f"""
            QMenu {{
                background-color: {COLOR_CARD};
                border: 1px solid {COLOR_BORDER};
                border-radius: 8px; padding: 6px;
                color: {COLOR_TEXT};
            }}
            QMenu::item {{ padding: 7px 18px; border-radius: 6px; font-size: 13px; }}
            QMenu::item:selected {{ background-color: {COLOR_ORANGE}; color: #FFFFFF; }}
            QMenu::item:disabled {{ color: {COLOR_TEXT_DIM}; }}
            QMenu::separator {{ height: 1px; background: {COLOR_BORDER}; margin: 5px 8px; }}
        """)

        idle = self.state not in ACTIVE_STATES
        has_profile = bool(self._current_profile())

        act_import = QAction(tr("menu.import"), self)
        act_import.setEnabled(idle)
        act_import.triggered.connect(self._import_profile)
        menu.addAction(act_import)

        act_reload = QAction(tr('menu.reload'), self)
        act_reload.setEnabled(idle)
        act_reload.triggered.connect(self._load_profiles)
        menu.addAction(act_reload)

        menu.addSeparator()

        act_forget = QAction(tr('menu.forget'), self)
        act_forget.setEnabled(has_profile and idle)
        act_forget.triggered.connect(self._forget_credentials)
        menu.addAction(act_forget)

        act_delete = QAction(tr('menu.delete'), self)
        act_delete.triggered.connect(self._delete_profile)
        act_delete.setEnabled(has_profile and idle)
        menu.addAction(act_delete)

        menu.addSeparator()

        act_auto = QAction(tr('menu.auto_compat'), self)
        act_auto.setCheckable(True)
        act_auto.setChecked(self._auto_compat_enabled())
        act_auto.toggled.connect(self._set_auto_compat)
        menu.addAction(act_auto)

        act_weak = QAction(tr('menu.weak_compat'), self)
        act_weak.setCheckable(True)
        act_weak.setChecked(self._allow_weak_compat)
        act_weak.setEnabled(self._auto_compat_enabled())
        act_weak.toggled.connect(self._set_allow_weak_compat)
        menu.addAction(act_weak)

        act_comp = QAction(tr('menu.compression'), self)
        act_comp.triggered.connect(self._set_compression)
        act_comp.setEnabled(has_profile)
        menu.addAction(act_comp)

        act_copy = QAction(tr('menu.copy'), self)
        act_copy.triggered.connect(self._copy_logs)
        menu.addAction(act_copy)

        menu.addSeparator()

        language_menu = menu.addMenu(tr("language.menu"))
        selected_language = self.config_store.get_setting("language")
        if not isinstance(selected_language, str) or selected_language not in available_languages():
            selected_language = get_language()
        language_actions = {}
        for code, name in available_languages().items():
            action = language_menu.addAction(name)
            action.setCheckable(True)
            action.setChecked(code == selected_language)
            action.triggered.connect(
                lambda checked, code=code: self._select_language(code, language_actions)
            )
            language_actions[code] = action

        autostart = menu.addAction(tr("autostart.label"))
        autostart.setCheckable(True)
        autostart.setChecked(self._autostart_path().exists())
        autostart.toggled.connect(lambda enabled: self._set_autostart(enabled, autostart))

        menu.addSeparator()

        act_about = QAction(tr('about.title'), self)
        act_about.triggered.connect(self._show_about)
        menu.addAction(act_about)

        act_quit = QAction(tr('menu.quit'), self)
        act_quit.triggered.connect(self._quit_app)
        menu.addAction(act_quit)

        menu.exec(self.menu_btn.mapToGlobal(self.menu_btn.rect().bottomLeft()))

    def _select_language(self, code, actions):
        self.config_store.set_setting("language", code)
        for language, action in actions.items():
            action.setChecked(language == code)
        ThemedMessageDialog.info(
            self, tr("language.restart_title"), tr("language.restart_body")
        )

    @staticmethod
    def _autostart_path():
        config_home = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
        return Path(config_home) / "autostart" / "openvpn3-gui.desktop"

    def _set_autostart(self, enabled, action):
        path = self._autostart_path()
        try:
            if enabled:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    "[Desktop Entry]\n"
                    "Type=Application\n"
                    "Name=ovpn3 GUI\n"
                    "Exec=openvpn3-gui --minimized\n"
                    "Icon=openvpn3-gui\n"
                    "Terminal=false\n"
                    "X-GNOME-Autostart-enabled=true\n",
                    encoding="utf-8",
                )
            else:
                path.unlink(missing_ok=True)
        except OSError as exc:
            action.blockSignals(True)
            action.setChecked(path.exists())
            action.blockSignals(False)
            ThemedMessageDialog.error(
                self, tr("autostart.label"), tr("autostart.error", error=exc)
            )

    def _show_help(self):
        ok, detail = self.config_store.secret_backend_status()
        HelpDialog(ok, detail, parent=self).exec()

    def _show_about(self):
        AboutDialog(
            APP_NAME, APP_VERSION, CREDIT_TEXT, QT_BINDING, parent=self
        ).exec()

    def _copy_logs(self):
        text = self.log_text.toPlainText()
        if not text:
            return
        profiles = self.config_store.data.get("profiles", {})
        usernames = [entry.get("username", "") for entry in profiles.values()
                     if isinstance(entry, dict)]
        usernames.append(self.user_input.text().strip())
        QApplication.clipboard().setText(mask_usernames(text, usernames))
        self.copy_log_btn.setText(tr("button.copied"))
        QTimer.singleShot(1500, lambda: self.copy_log_btn.setText(tr("button.copy")))

    def _toggle_logs(self):
        self._set_logs_collapsed(not self._logs_collapsed)

    def _set_logs_collapsed(self, collapsed):
        self._logs_collapsed = bool(collapsed)
        self.log_text.setVisible(not self._logs_collapsed)
        arrow = "▸" if self._logs_collapsed else "▾"
        self.log_toggle_btn.setText(tr("logs.heading", arrow=arrow))
        self._sync_minimum_height()

    def _focus_logs(self):
        if self._logs_collapsed:
            self._set_logs_collapsed(False)
        bar = self.log_text.verticalScrollBar()
        bar.setValue(bar.maximum())

    def _forget_credentials(self):
        profile = self._current_profile()
        if not profile:
            return
        confirmed = ThemedMessageDialog.confirm(
            self,
            tr('credentials.forget_title'),
            tr('credentials.forget_confirm', p0=profile),
            confirm_text=tr('button.delete'),
            cancel_text=tr('button.cancel'),
            danger=True,
        )
        if not confirmed:
            return
        self.config_store.forget_profile(profile)
        self.user_input.clear()
        self.pass_input.clear()
        self.append_log(self.active_session_token,
                        tr('logs.credentials_forgotten', p0=profile))

    def _delete_profile(self):
        """Xoá profile khỏi openvpn3 kèm thông tin đăng nhập đã lưu."""
        profile = self._current_profile()
        if not profile:
            return

        active = OpenVPN3Wrapper.find_session(profile)
        if active:
            ThemedMessageDialog.warning(
                self, tr('profile.in_use'),
                tr('profile.in_use_body', p0=profile),
            )
            return

        confirmed = ThemedMessageDialog.confirm(
            self,
            tr('profile.delete_title'),
            tr('profile.delete_confirm', p0=profile),
            confirm_text=tr('profile.delete_title'),
            cancel_text=tr('button.cancel'),
            danger=True,
            default_cancel=True,
        )
        if not confirmed:
            return

        ok, message = OpenVPN3Wrapper.remove_config(profile)

        if not ok:
            ThemedMessageDialog.error(self, tr('profile.delete_failed'), message)
            self.append_log(self.active_session_token, f"!! {message}")
            return

        self.config_store.forget_profile(profile)
        self.append_log(self.active_session_token, f"-> {message}")
        self._load_profiles()

    def on_compat_applied(self, token, items, weakens):
        """
        App vừa tự điều chỉnh cấu hình cho tương thích với server.
        """
        if not items:
            return

        summary = "; ".join(items)
        if any(str(i).endswith(tr('compat.not_allowed')) for i in items):
            title = tr('compat.needs_permission')
        elif weakens:
            title = tr('compat.adapted_weaker')
        else:
            title = tr('compat.adapted')

        try:
            self.tray.showMessage(
                title, summary,
                TRAY_MSG_WARN if weakens else TRAY_MSG_INFO, 6000,
            )
        except Exception:
            pass

        self.banner.show_message(
            f"{title}: {summary}",
            kind="warning" if weakens else "info",
            tag="compat",
        )
        self._sync_minimum_height()

    def _auto_compat_enabled(self):
        return self._auto_compat

    def _set_auto_compat(self, enabled):
        self._auto_compat = bool(enabled)
        self.config_store.set_setting("auto_compat", self._auto_compat)
        state = tr('setting.on') if self._auto_compat else tr('setting.off')
        self.append_log(
            self.active_session_token,
            tr('logs.auto_compat', p0=state),
        )

    def _set_allow_weak_compat(self, enabled):
        self._allow_weak_compat = bool(enabled)
        self.config_store.set_setting("allow_weak_compat", self._allow_weak_compat)
        state = tr('setting.on') if self._allow_weak_compat else tr('setting.off')
        self.append_log(
            self.active_session_token,
            tr('logs.weak_compat', p0=state),
        )

    def _set_compression(self):
        """Đặt chế độ nén cho profile đang chọn, gọi từ menu."""
        profile = self._current_profile()
        if not profile:
            return

        current = OpenVPN3Wrapper.get_config_overrides(profile).get(
            "allow-compression", "no"
        )
        dlg = CompressionDialog(profile, current, parent=self)
        if dlg.exec() != QDialog.DialogCode.Accepted or dlg.selected_mode is None:
            return

        ok, message = OpenVPN3Wrapper.set_config_override(
            profile, "allow-compression", dlg.selected_mode
        )
        self.append_log(self.active_session_token, f"[app] {message}")
        if not ok:
            ThemedMessageDialog.error(self, tr('config.override_failed_title'), message)

    def _quit_app(self):
        self._stop_workers()
        self.tray.hide()
        QApplication.instance().quit()

    # --- Mật khẩu & Validation -----------------------------------------------

    def _refresh_eye_icon(self):
        icon_name = "eye-off.svg" if self.show_password else "eye.svg"
        path = asset(icon_name)
        if path:
            self.eye_btn.setIcon(QIcon(path))
            self.eye_btn.setIconSize(QSize(18, 18))
            self.eye_btn.setText("")
        else:
            self.eye_btn.setIcon(QIcon())
            self.eye_btn.setText("\U0001F441" if not self.show_password else "✕")

        if self.show_password:
            self.eye_btn.setStyleSheet(
                f"background-color: {COLOR_ORANGE};"
                f"border: 1px solid {COLOR_ORANGE};"
                "border-radius: 10px; color: #FFFFFF;"
            )
        else:
            self.eye_btn.setStyleSheet("")

    def _toggle_password_visibility(self):
        self.show_password = not self.show_password
        self.pass_input.setEchoMode(ECHO_NORMAL if self.show_password else ECHO_PASSWORD)
        self._refresh_eye_icon()

    def _set_input_invalid(self, widget, invalid):
        widget.setProperty("invalid", "true" if invalid else "false")
        widget.style().unpolish(widget)
        widget.style().polish(widget)

    def _clear_validation_error(self):
        self.error_msg_lbl.setVisible(False)
        self._set_input_invalid(self.user_input, False)
        self._set_input_invalid(self.pass_input, False)

    def _enable_manual_creds(self):
        self._manual_creds_override = True
        self._refresh_drawer_mode()
        self.user_input.setFocus()

    def _refresh_drawer_mode(self):
        """Hiển thị cụm nhập tài khoản / cert-only / tóm tắt đúng theo state."""
        profile = self._current_profile()
        active = self.state in ACTIVE_STATES

        self.profile_combo.setEnabled(not active)
        self.import_btn.setEnabled(not active)
        lock_tip = tr('profile.unlock_tip') if active else ""
        self.profile_combo.setToolTip(lock_tip)
        self.import_btn.setToolTip(lock_tip)

        if active:
            self.cred_form_widget.setVisible(False)
            self.cert_only_widget.setVisible(False)
            username = self.user_input.text().strip()
            if username:
                summary = tr('credentials.account', p0=username)
            elif not self._current_details.get("auth_user_pass", True):
                summary = tr('credentials.cert_summary')
            else:
                summary = tr('credentials.existing')
            self.cred_summary_lbl.setText(summary)
            self.cred_summary_widget.setVisible(True)
            return

        self.cred_summary_widget.setVisible(False)

        if not profile:
            self.cert_only_widget.setVisible(False)
            self.cred_form_widget.setVisible(True)
            self._set_cred_inputs_enabled(False)
            return

        needs_creds = (
            self._current_details.get("auth_user_pass", True)
            or self._manual_creds_override
        )
        if needs_creds:
            self.cert_only_widget.setVisible(False)
            self.cred_form_widget.setVisible(True)
            self._set_cred_inputs_enabled(True)
        else:
            self.cred_form_widget.setVisible(False)
            self.cert_only_widget.setVisible(True)

    def _set_cred_inputs_enabled(self, enabled):
        self.user_input.setEnabled(enabled)
        self.pass_input.setEnabled(enabled)
        self.eye_btn.setEnabled(enabled)
        self.remember_cb.setEnabled(enabled)

    # --- Tray ----------------------------------------------------------------

    def _setup_tray(self):
        self.tray = QSystemTrayIcon(self)
        self.tray.setIcon(self._tray_icon("DISCONNECTED"))
        self.tray.setToolTip(tr("tray.tooltip", app=APP_NAME, status=tr("status.disconnected")))
        self.tray.activated.connect(self._on_tray_activated)

        tray_menu = QMenu()
        self.tray_status_action = QAction(tr('tray.disconnected'), self)
        self.tray_status_action.setEnabled(False)

        show_action = QAction(tr('tray.show'), self)
        show_action.triggered.connect(self._show_window)

        self.tray_connect_action = QAction(tr('tray.connect'), self)
        self.tray_connect_action.triggered.connect(self._connect_vpn)

        self.tray_disconnect_action = QAction(tr('tray.disconnect'), self)
        self.tray_disconnect_action.triggered.connect(self._disconnect_vpn)
        self.tray_disconnect_action.setEnabled(False)

        quit_action = QAction(tr('tray.quit'), self)
        quit_action.triggered.connect(self._quit_app)

        tray_menu.addAction(self.tray_status_action)
        tray_menu.addSeparator()
        tray_menu.addAction(show_action)
        tray_menu.addSeparator()
        tray_menu.addAction(self.tray_connect_action)
        tray_menu.addAction(self.tray_disconnect_action)
        tray_menu.addSeparator()
        tray_menu.addAction(quit_action)

        self.tray.setContextMenu(tray_menu)
        self.tray.show()

    def _on_tray_activated(self, reason):
        if reason == QSystemTrayIcon.ActivationReason.Trigger:
            self._show_window()

    def _show_window(self):
        self.showNormal()
        self.raise_()
        self.activateWindow()

    def _tray_icon(self, state):
        """
        Icon tray [•]: ngoặc xám sáng cố định, chấm giữa đổi màu theo trạng
        thái. Kết quả được cache theo state vì hàm này bị gọi mỗi lần đổi
        trạng thái.
        """
        if state in self._tray_icon_cache:
            return self._tray_icon_cache[state]

        color = TRAY_DOT_BY_STATE.get(state, TRAY_DOT_BY_STATE["DISCONNECTED"])
        icon = QIcon()

        for size in TRAY_ICON_SIZES:
            icon.addPixmap(self._render_tray_pixmap(size, color))

        if icon.isNull():
            icon = self._draw_dot_icon(color)

        self._tray_icon_cache[state] = icon
        return icon

    def _render_tray_pixmap(self, size, dot_color):
        # Lưới 128; ngoặc kéo sát mép để icon tray 16-22 px vẫn đủ to
        k = size / 128.0
        pixmap = QPixmap(size, size)
        pixmap.fill(COLOR_TRANSPARENT)

        painter = QPainter(pixmap)
        painter.setRenderHint(RENDER_ANTIALIAS)

        pen = QPen(QColor("#D0D7DE"))
        pen.setWidthF(max(16 * k, 1.5))
        pen.setCapStyle(Qt.PenCapStyle.SquareCap)
        pen.setJoinStyle(Qt.PenJoinStyle.MiterJoin)
        painter.setPen(pen)
        painter.setBrush(BRUSH_NONE)
        for xs in ((36, 14), (92, 114)):
            path = QPainterPath()
            path.moveTo(xs[0] * k, 14 * k)
            path.lineTo(xs[1] * k, 14 * k)
            path.lineTo(xs[1] * k, 114 * k)
            path.lineTo(xs[0] * k, 114 * k)
            painter.drawPath(path)

        dot = max(44 * k, 5.0)
        painter.setPen(PEN_NONE)
        painter.setBrush(QColor(dot_color))
        painter.drawEllipse(QRectF(size / 2 - dot / 2, size / 2 - dot / 2, dot, dot))

        painter.end()
        return pixmap

    def _draw_dot_icon(self, color_hex):
        pixmap = QPixmap(32, 32)
        pixmap.fill(COLOR_TRANSPARENT)
        painter = QPainter(pixmap)
        painter.setRenderHint(RENDER_ANTIALIAS)
        painter.setPen(PEN_NONE)
        painter.setBrush(QColor(color_hex))
        painter.drawEllipse(4, 4, 24, 24)
        painter.end()
        return QIcon(pixmap)

    # --- Profile -------------------------------------------------------------

    def _current_profile(self):
        text = self.profile_combo.currentText()
        if not text or text == tr('profile.not_found'):
            return ""
        return text

    def _reload_profiles_if_idle(self):
        if self.state not in ACTIVE_STATES:
            self._load_profiles()

    def _import_profile_if_idle(self):
        if self.state not in ACTIVE_STATES:
            self._import_profile()

    def _load_profiles(self):
        self.profile_combo.blockSignals(True)
        self.profile_combo.clear()

        configs = OpenVPN3Wrapper.get_imported_configs()
        if configs:
            self.profile_combo.addItems(configs)
            last = self.config_store.get_last_profile()
            if last in configs:
                self.profile_combo.setCurrentIndex(self.profile_combo.findText(last))
        else:
            self.profile_combo.addItem(tr('profile.not_found'))

        self.profile_combo.blockSignals(False)
        self._on_profile_changed()

    def _update_profile_badges(self):
        details = self._current_details
        proto = (details.get("proto") or "").upper()
        port = details.get("port") or ""
        if proto and port:
            self.proto_badge.setText(f"{proto} · {port}")
            self.proto_badge.setVisible(True)
        elif proto or port:
            self.proto_badge.setText(proto or port)
            self.proto_badge.setVisible(True)
        else:
            self.proto_badge.setVisible(False)

        if details.get("static_challenge"):
            self.auth_badge.setText(tr("credentials.otp_badge"))
            self.auth_badge.setVisible(True)
        elif self._current_profile() and not details.get("auth_user_pass", True):
            self.auth_badge.setText(tr("credentials.cert_badge"))
            self.auth_badge.setVisible(True)
        else:
            self.auth_badge.setVisible(False)

        if self.state == "CONNECTED" and self._tunnel_device:
            self.device_badge.setText(self._tunnel_device)
            self.device_badge.setVisible(True)
        else:
            self.device_badge.setVisible(False)

    def _on_profile_changed(self):
        if self.state in ACTIVE_STATES:
            return

        profile = self._current_profile()
        self._manual_creds_override = False
        self.error_callout.setVisible(False)

        if not profile:
            self._current_details = {
                "host": "", "port": "", "proto": "",
                "static_challenge": False, "auth_user_pass": True,
            }
            self.prof_name_lbl.setText(tr('profile.none'))
            self.prof_host_lbl.setText(tr('profile.import_hint'))
            self.action_btn.setEnabled(False)
            self.user_input.clear()
            self.pass_input.clear()
            self._update_profile_badges()
            self._refresh_drawer_mode()
            if self.state == "DISCONNECTED":
                self.uptime_label.setText(tr('profile.none'))
            return

        self.action_btn.setEnabled(True)
        self.prof_name_lbl.setText(profile)

        details = OpenVPN3Wrapper.get_profile_details(profile)
        self._current_details = details
        server = OpenVPN3Wrapper.format_server(
            details["host"], details["port"], details["proto"]
        )
        self.prof_host_lbl.setText(server or tr('profile.server_unknown'))
        self._update_profile_badges()

        self.config_store.set_last_profile(profile)
        creds = self.config_store.get_profile_credentials(profile)
        self.user_input.setText(creds["username"])
        self.pass_input.setText(creds["password"])
        self.remember_cb.setChecked(creds["remember"])
        self._clear_validation_error()
        self._refresh_drawer_mode()
        if self.state == "DISCONNECTED":
            self.uptime_label.setText(tr('status.ready'))
        self._sync_minimum_height()

    def _import_profile(self):
        file_path, _ = QFileDialog.getOpenFileName(
            self, tr("profile.import_title"), os.path.expanduser("~"),
            tr('profile.file_filter'),
        )
        if not file_path:
            return
        self._import_ovpn_path(file_path)

    def _import_ovpn_path(self, file_path):
        name = os.path.splitext(os.path.basename(file_path))[0]
        ok, message = OpenVPN3Wrapper.import_config(file_path, name=name)

        if ok:
            self.append_log(self.active_session_token,
                            tr('logs.profile_imported', p0=name))
            self._load_profiles()
            index = self.profile_combo.findText(name)
            if index >= 0:
                self.profile_combo.setCurrentIndex(index)
        else:
            ThemedMessageDialog.error(self, tr('profile.import_error'), message)

    def _warn_if_no_keyring(self):
        messages = []

        ok, detail = self.config_store.secret_backend_status()
        if not ok:
            messages.append(
                tr('keyring.unavailable_banner', p0=detail)
            )
        elif self.config_store.migrated_profiles:
            names = ", ".join(self.config_store.migrated_profiles)
            self.append_log(
                0, tr('logs.password_migrated', p0=names)
            )

        if self.config_store.plaintext_left:
            names = ", ".join(self.config_store.plaintext_left)
            messages.append(tr('keyring.plaintext_left', p0=names))

        if messages:
            self.banner.show_message("  ".join(messages), kind="warning", tag="keyring")
            self._sync_minimum_height()

    # --- Nhận session đang chạy khi mở app -----------------------------------

    def _adopt_existing_session(self):
        profile = self._current_profile()
        if not profile:
            return

        entry = OpenVPN3Wrapper.find_session(profile)
        if not entry:
            return

        if not entry["connected"]:
            self.append_log(
                0, tr('logs.session_inactive', p0=profile, p1=entry['minor'])
            )
            return

        self._adopt_session(entry)

    def _is_busy(self):
        if self.state in ACTIVE_STATES:
            return True
        return any(
            w is not None and w.is_alive()
            for w in (self.worker, self.monitor, self.disconn_worker)
        )

    def _poll_external_sessions(self):
        if self._session_poll_busy or self._is_busy():
            return
        self._session_poll_busy = True
        token = self.active_session_token

        def run():
            try:
                entries = OpenVPN3Wrapper.list_sessions()
            except Exception:
                entries = []
            self.signals.sessions_signal.emit(token, entries)

        threading.Thread(target=run, daemon=True).start()

    def _on_sessions_polled(self, token, entries):
        self._session_poll_busy = False
        # Người dùng vừa bấm kết nối/ngắt trong lúc poll: kết quả đã cũ.
        if token != self.active_session_token or self._is_busy():
            return

        known = [
            self.profile_combo.itemText(i)
            for i in range(self.profile_combo.count())
        ]
        for e in entries:
            name = e.get("config_name", "")
            if (e.get("connected") and name not in known
                    and e["path"] not in self._reported_unknown_sessions):
                self._reported_unknown_sessions.add(e["path"])
                self.append_log(0, tr('logs.session_unknown_profile', p0=name))

        entry = OpenVPN3Wrapper.pick_external_session(
            entries, known, self._current_profile()
        )
        if not entry:
            return

        index = self.profile_combo.findText(entry["config_name"])
        if index >= 0 and index != self.profile_combo.currentIndex():
            self.profile_combo.setCurrentIndex(index)

        self._adopt_session(entry)
        try:
            self.tray.showMessage(
                tr('tray.external_title'),
                tr('tray.external_body', p0=entry["config_name"]),
                TRAY_MSG_INFO, 5000,
            )
        except Exception:
            pass

    def _adopt_session(self, entry):
        profile = entry["config_name"]
        self.active_session_token += 1
        token = self.active_session_token
        self._connected_profile = profile
        self._tunnel_device = entry.get("device", "")

        server = OpenVPN3Wrapper.format_server(
            entry["host"], str(entry["port"]) if entry["port"] else "", entry["proto"]
        )
        if server:
            self.prof_host_lbl.setText(server)

        started = OpenVPN3Wrapper.get_session_start_time(entry)
        self.session_started_at = started if started else time.time()

        self.append_log(token, tr('logs.session_adopted', p0=entry['path']))
        self.update_status_ui(token, "CONNECTED", tr('status.existing'))

        self.monitor = VPNMonitorWorker(
            token=token,
            session_path=entry["path"],
            log_callback=self._emit_log,
            status_callback=self._emit_status,
            stats_callback=self._emit_stats,
            device_callback=self._emit_device,
        )
        self.monitor.start()

    # --- Callback từ worker thread -------------------------------------------

    def _emit_log(self, token, text):
        self.signals.log_signal.emit(token, text)

    def _emit_status(self, token, status, detail):
        self.signals.status_signal.emit(token, status, detail)

    def _emit_stats(self, token, bytes_in, bytes_out):
        self.signals.stats_signal.emit(token, bytes_in, bytes_out)

    def _emit_device(self, token, device_name):
        self.signals.device_signal.emit(token, device_name)

    def _emit_compat(self, token, items, weakens):
        self.signals.compat_signal.emit(token, list(items), bool(weakens))

    def on_device_ready(self, token, device_name):
        if token != self.active_session_token:
            return
        self._tunnel_device = device_name
        self._update_profile_badges()

    def _ask_challenge_blocking(self, token, label, visible):
        """Gọi từ worker thread, chặn tới khi người dùng trả lời trên UI."""
        holder = {"value": None}
        event = threading.Event()
        self.signals.challenge_signal.emit(token, label, visible, holder, event)
        if not event.wait(timeout=CHALLENGE_TIMEOUT):
            return None
        return holder["value"]

    def on_challenge_requested(self, token, label, visible, holder, event):
        """Chạy trên GUI thread."""
        try:
            if token != self.active_session_token:
                return
            self._show_window()
            dialog = ChallengeDialog(label, visible, self)
            if dialog.exec() == QDialog.DialogCode.Accepted:
                holder["value"] = dialog.value()
            else:
                holder["value"] = None
        finally:
            event.set()

    # --- Kết nối / ngắt ------------------------------------------------------

    def _on_password_return(self):
        """
        Enter trong ô mật khẩu CHỈ được kết nối, không bao giờ ngắt.
        """
        if self.state in ACTIVE_STATES:
            return
        self._connect_vpn()

    def _on_action_btn_clicked(self):
        if self.state in ACTIVE_STATES:
            self._disconnect_vpn()
        else:
            self._connect_vpn()

    def _stop_workers(self):
        for worker in (self.worker, self.monitor):
            if worker and worker.is_alive():
                worker.stop()
        self.worker = None
        self.monitor = None

    def _connect_vpn(self):
        profile = self._current_profile()
        if not profile:
            self.error_msg_lbl.setText(tr('credentials.choose_profile'))
            self.error_msg_lbl.setVisible(True)
            return

        needs_creds = (
            self._current_details.get("auth_user_pass", True)
            or self._manual_creds_override
        )
        username = self.user_input.text().strip()
        password = self.pass_input.text()

        if needs_creds:
            has_error = False
            if not username:
                self._set_input_invalid(self.user_input, True)
                has_error = True
            if not password:
                self._set_input_invalid(self.pass_input, True)
                has_error = True

            if has_error:
                self.error_msg_lbl.setText(tr('credentials.required'))
                self.error_msg_lbl.setVisible(True)
                return

        self._clear_validation_error()
        self.error_callout.setVisible(False)
        self.banner.clear_if_tag("compat")

        if needs_creds:
            self.config_store.set_profile_credentials(
                profile, username, password, self.remember_cb.isChecked()
            )
        else:
            username = ""
            password = ""

        self._stop_workers()
        self.active_session_token += 1
        token = self.active_session_token
        self._connected_profile = profile
        self._tunnel_device = ""

        self._reset_stats()
        self.update_status_ui(token, "CONNECTING", tr('status.starting'))

        self.worker = VPNConnectWorker(
            token=token,
            config_name=profile,
            username=username,
            password=password,
            log_callback=self._emit_log,
            status_callback=self._emit_status,
            stats_callback=self._emit_stats,
            challenge_callback=self._ask_challenge_blocking,
            compat_callback=self._emit_compat,
            auto_compat=self._auto_compat_enabled(),
            allow_weaken=self._allow_weak_compat,
            device_callback=self._emit_device,
        )
        self.worker.start()

    def _disconnect_vpn(self):
        profile = self._connected_profile or self._current_profile()
        self._stop_workers()

        self.active_session_token += 1
        token = self.active_session_token

        self.disconn_worker = VPNDisconnectWorker(
            token=token,
            config_name=profile or None,
            status_callback=self._emit_status,
            log_callback=self._emit_log,
        )
        self.disconn_worker.start()

    # --- Cập nhật UI ---------------------------------------------------------

    def update_status_ui(self, token, status, detail=""):
        if token != self.active_session_token:
            return

        self.state = status
        self.profile_card.set_state(status)
        self.status_icon.set_state(status)

        if detail:
            self.uptime_label.setToolTip(detail)

        if status == "CONNECTED":
            self.status_title.setText(tr("status.connected"))
            self.status_title.setStyleSheet(
                f"font-size: 18px; font-weight: bold; color: {COLOR_GREEN};"
            )
            self.uptime_label.setStyleSheet(
                f"font-size: 14px; color: {COLOR_TEXT}; font-weight: 600;"
            )
            self.action_btn.setText(tr("button.disconnect"))
            self._set_btn_connected(True)
            self.error_callout.setVisible(False)
            self.graph_container.setVisible(True)

            active_prof = self._connected_profile or self._current_profile()
            self.tray.setIcon(self._tray_icon("CONNECTED"))
            self.tray.setToolTip(tr("tray.connected_tooltip", app=APP_NAME, profile=active_prof))
            self.tray_status_action.setText(tr('tray.profile_connected', p0=active_prof))
            self.tray_connect_action.setEnabled(False)
            self.tray_disconnect_action.setEnabled(True)

            if self.session_started_at is None:
                self.session_started_at = time.time()
            self._tick()
            if not self.tick_timer.isActive():
                self.tick_timer.start(1000)

        elif status in ("CONNECTING", "CHALLENGE"):
            label = tr("status.connecting") if status == "CONNECTING" else tr('status.challenge')
            self.status_title.setText(label)
            self.status_title.setStyleSheet(
                f"font-size: 18px; font-weight: bold; color: {COLOR_AMBER};"
            )
            self.uptime_label.setText(detail or tr('status.establishing'))
            self.uptime_label.setStyleSheet(
                "font-size: 12px; color: #CBD5E1; font-weight: 500;"
            )
            self.action_btn.setText(tr("button.cancel"))
            self._set_btn_connected(False)
            self.error_callout.setVisible(False)
            self.graph_container.setVisible(False)

            self.tray.setIcon(self._tray_icon(status))
            self.tray.setToolTip(tr("tray.tooltip", app=APP_NAME, status=detail or tr("status.connecting")))
            self.tray_status_action.setText(detail or tr('status.connecting_detail'))
            self.tray_connect_action.setEnabled(False)
            self.tray_disconnect_action.setEnabled(True)

        elif status == "DISCONNECTED":
            self._connected_profile = ""
            self._tunnel_device = ""
            self.status_title.setText(tr("status.disconnected"))
            self.status_title.setStyleSheet(
                f"font-size: 18px; font-weight: bold; color: {COLOR_TEXT_MUTED};"
            )
            self.uptime_label.setStyleSheet(
                f"font-size: 12px; color: {COLOR_TEXT_DIM}; font-weight: 500;"
            )
            self.action_btn.setText(tr("button.connect"))
            self._set_btn_connected(False)
            self._reset_stats()
            self.error_callout.setVisible(False)
            self.graph_container.setVisible(False)

            sub = detail if detail == tr('status.auth_cancelled') else (
                tr('status.ready') if self._current_profile() else tr('profile.none')
            )
            self.uptime_label.setText(sub)

            self.tray.setIcon(self._tray_icon("DISCONNECTED"))
            self.tray.setToolTip(tr("tray.tooltip", app=APP_NAME, status=tr("status.disconnected")))
            self.tray_status_action.setText(tr('tray.disconnected'))
            self.tray_connect_action.setEnabled(bool(self._current_profile()))
            self.tray_disconnect_action.setEnabled(False)

        elif status == "ERROR":
            self._connected_profile = ""
            self._tunnel_device = ""
            self.status_title.setText(tr("status.failed"))
            self.status_title.setStyleSheet(
                f"font-size: 18px; font-weight: bold; color: {COLOR_RED};"
            )
            self.uptime_label.setText(tr('status.check_details'))
            self.uptime_label.setStyleSheet(
                "font-size: 12px; color: #FCA5A5; font-weight: 500;"
            )
            self.action_btn.setText(tr("button.connect"))
            self._set_btn_connected(False)
            self._reset_stats()
            self.graph_container.setVisible(False)

            if detail:
                summary = detail if len(detail) <= 140 else detail[:137] + "..."
                self.error_detail_lbl.setText(summary)
                self.error_callout.setVisible(True)
                self.append_log(token, f"!! {detail}")
                lowered = detail.lower()
                if "auth" in lowered or tr('status.auth_keyword') in lowered:
                    if self.cred_form_widget.isVisible():
                        self._set_input_invalid(self.user_input, True)
                        self._set_input_invalid(self.pass_input, True)
            else:
                self.error_callout.setVisible(False)

            self.tray.setIcon(self._tray_icon("ERROR"))
            self.tray.setToolTip(tr("tray.tooltip", app=APP_NAME, status=tr("status.error")))
            self.tray_status_action.setText(tr('status.failed_detail'))
            self.tray_connect_action.setEnabled(bool(self._current_profile()))
            self.tray_disconnect_action.setEnabled(False)

        self._update_profile_badges()
        self._refresh_drawer_mode()
        self._sync_minimum_height()

    def _sync_minimum_height(self):
        """Bảo đảm cửa sổ không bị co nhỏ hơn nội dung thực tế gây đè widget."""
        central = self.centralWidget()
        if central is None:
            return
        if central.layout() is not None:
            central.layout().activate()
        needed = central.minimumSizeHint().height()
        floor = max(480, needed)
        self.setMinimumHeight(floor)
        if self.height() < floor:
            self.resize(self.width(), floor)

    def _set_btn_connected(self, connected):
        self.action_btn.setProperty("connected", "true" if connected else "false")
        self.action_btn.style().unpolish(self.action_btn)
        self.action_btn.style().polish(self.action_btn)

    def _reset_stats(self):
        self.tick_timer.stop()
        self.session_started_at = None
        self.prev_bytes_in = None
        self.prev_bytes_out = None
        self.prev_sample_time = None
        self.last_stats_at = None
        self.dl_speed_lbl.setText(tr("traffic.rate_bytes", value=0))
        self.ul_speed_lbl.setText(tr("traffic.rate_bytes", value=0))
        self.freshness_lbl.setText("")
        self.total_bytes_lbl.setText("")
        self.graph_widget.clear()

    def on_stats(self, token, bytes_in, bytes_out):
        """Nhận số byte tích luỹ từ worker thread."""
        if token != self.active_session_token:
            return

        now = time.time()
        self.last_stats_at = now
        self.total_bytes_lbl.setText(
            tr('traffic.total', p0=format_bytes(bytes_in), p1=format_bytes(bytes_out))
        )

        if self.prev_bytes_in is None or self.prev_sample_time is None:
            self.prev_bytes_in = bytes_in
            self.prev_bytes_out = bytes_out
            self.prev_sample_time = now
            return

        elapsed = max(now - self.prev_sample_time, 0.1)

        delta_in = max(bytes_in - self.prev_bytes_in, 0)
        delta_out = max(bytes_out - self.prev_bytes_out, 0)

        self.prev_bytes_in = bytes_in
        self.prev_bytes_out = bytes_out
        self.prev_sample_time = now

        dl_rate = delta_in / elapsed
        ul_rate = delta_out / elapsed

        self.dl_speed_lbl.setText(format_rate(dl_rate))
        self.ul_speed_lbl.setText(format_rate(ul_rate))
        self.graph_widget.add_data(dl_rate / 1024.0, ul_rate / 1024.0)

    def _tick(self):
        """Chạy mỗi giây trên GUI thread. Không gọi D-Bus."""
        if self.state == "CONNECTED" and self.session_started_at is not None:
            total = int(time.time() - self.session_started_at)
            hours, rem = divmod(max(total, 0), 3600)
            minutes, seconds = divmod(rem, 60)
            self.uptime_label.setText(f"{hours:02d}:{minutes:02d}:{seconds:02d}")

        if self.last_stats_at is not None:
            age = int(time.time() - self.last_stats_at)
            if age <= 1:
                self.freshness_lbl.setText(tr('traffic.fresh'))
            else:
                self.freshness_lbl.setText(tr('traffic.age', p0=age))

    def append_log(self, token, text):
        if token and token != self.active_session_token:
            return

        scrollbar = self.log_text.verticalScrollBar()
        at_bottom = scrollbar.value() >= max(scrollbar.maximum() - 24, 0)

        stamp = time.strftime("%H:%M:%S")
        line = str(text)

        cursor = self.log_text.textCursor()
        cursor.movePosition(QTextCursor.MoveOperation.End)
        if self.log_text.document().characterCount() > 1:
            cursor.insertText("\n")

        stamp_fmt = QTextCharFormat()
        stamp_fmt.setForeground(QColor(COLOR_TEXT_DIM))
        cursor.insertText(f"{stamp}  ", stamp_fmt)

        msg_fmt = QTextCharFormat()
        if any(tag in line for tag in ("[ERROR]", "[CRIT]", "[FATAL]")) or line.startswith("!!"):
            msg_fmt.setForeground(QColor("#F87171"))
        elif "[WARN]" in line:
            msg_fmt.setForeground(QColor("#FBBF24"))
        elif line.startswith("[app]") or line.startswith("->"):
            msg_fmt.setForeground(QColor("#14BA52" if line == tr("logs.tunnel_connected") else "#CBD5E1"))
        else:
            msg_fmt.setForeground(QColor("#7DD3FC"))

        cursor.insertText(line, msg_fmt)

        if at_bottom:
            scrollbar.setValue(scrollbar.maximum())

    # --- Đóng cửa sổ ---------------------------------------------------------

    def closeEvent(self, event):
        if self.tray.isVisible():
            self.hide()
            if not self._tray_minimized_notified:
                self._tray_minimized_notified = True
                self.tray.showMessage(
                    APP_NAME, tr('tray.minimized'),
                    TRAY_MSG_INFO, 2000,
                )
            event.ignore()
        else:
            self._stop_workers()
            event.accept()


def load_brand_font():
    """Nạp font Inter đóng kèm nếu có."""
    fonts_dir = os.path.join(app_dir, "assets", "fonts")
    if not os.path.isdir(fonts_dir):
        return
    for name in sorted(os.listdir(fonts_dir)):
        if name.lower().endswith((".ttf", ".otf")):
            QFontDatabase.addApplicationFont(os.path.join(fonts_dir, name))


def _initialize_language():
    language = get_language()
    try:
        with open(CONFIG_FILE, encoding="utf-8") as config_file:
            data = json.load(config_file)
        settings = data.get("settings", {}) if isinstance(data, dict) else {}
        if isinstance(settings, dict) and settings.get("language") in available_languages():
            language = settings["language"]
    except (OSError, ValueError):
        pass
    set_language(language)


def main():
    _initialize_language()
    minimized = "--minimized" in sys.argv[1:]
    qt_args = [arg for arg in sys.argv if arg != "--minimized"]
    app = QApplication(qt_args)
    app.setApplicationName(APP_NAME)
    app.setApplicationDisplayName(APP_NAME)

    app.setDesktopFileName(DESKTOP_FILE_NAME)
    app.setWindowIcon(load_app_icon())
    app.setQuitOnLastWindowClosed(False)

    if activate_running_instance():
        print(tr('startup.already_running'))
        return 0

    load_brand_font()

    window = MainWindow()
    if not minimized or not QSystemTrayIcon.isSystemTrayAvailable():
        window.show()
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
