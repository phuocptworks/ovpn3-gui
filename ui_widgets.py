"""
Các widget vẽ tay và hộp thoại dark-theme cho openvpn3-gui.

Chỉ dùng Qt 6 (qua qt_compat.py) và giữ nguyên bảng màu dark theme +
bộ nhận diện OpenVPN chính thức.
"""

from i18n import tr

import math
import os
from collections import deque

from qt_compat import (
    Qt, QTimer, QSize, QRectF, QPointF,
    QPainter, QColor, QFont, QPen, QBrush, QPainterPath, QIcon,
    QLinearGradient,
    QWidget, QFrame, QLabel, QPushButton, QLineEdit, QDialog,
    QVBoxLayout, QHBoxLayout, QRadioButton, QButtonGroup, QSizePolicy,
    ALIGN_LEFT, ALIGN_CENTER, ALIGN_RIGHT, ALIGN_VCENTER,
    CURSOR_HAND, PEN_NONE, PEN_DASH, BRUSH_NONE,
    ECHO_NORMAL, ECHO_PASSWORD, RENDER_ANTIALIAS,
)

ASSETS_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "assets")

# Bảng màu dark theme của app
COLOR_BG = "#0D111A"
COLOR_CARD = "#171E2B"
COLOR_CARD_ALT = "#222B3A"
COLOR_BORDER = "#2D3748"
COLOR_BORDER_HOVER = "#4A5568"
COLOR_TEXT = "#F0EEE9"  # Pantone 11-4201 Cloud Dancer
COLOR_TEXT_MUTED = "#94A3B8"
COLOR_TEXT_DIM = "#64748B"
COLOR_GRID = "#252F42"

# Bảng màu ovpn3 GUI: cam = nút bấm, xanh/vàng/đỏ = trạng thái
COLOR_ORANGE = "#E7632B"  # Porsche Lava Orange (M2A), xấp xỉ trên màn hình
COLOR_ORANGE_DARK = "#C94F1C"
COLOR_GREEN = "#14BA52"  # Porsche Python Green (M6C), xấp xỉ trên màn hình
COLOR_RED = "#F85149"
COLOR_RED_DARK = "#DA3633"
COLOR_AMBER = "#E3A008"
COLOR_INFO = "#38BDF8"


def asset(name):
    """Đường dẫn tới file trong assets/, hoặc chuỗi rỗng nếu không có."""
    path = os.path.join(ASSETS_DIR, name)
    return path if os.path.exists(path) else ""


def format_rate(bytes_per_sec):
    """Định dạng tốc độ từ B/s sang đơn vị hợp lý."""
    if bytes_per_sec < 1024:
        return tr("traffic.rate_bytes", value=bytes_per_sec)
    if bytes_per_sec < 1024 * 1024:
        return tr("traffic.rate_kb", value=bytes_per_sec / 1024)
    return tr("traffic.rate_mb", value=bytes_per_sec / (1024 * 1024))


def format_bytes(total_bytes):
    """Định dạng dung lượng tích luỹ sang B / KB / MB / GB."""
    val = max(float(total_bytes), 0.0)
    for unit in ("B", "KB", "MB", "GB"):
        if val < 1024.0 or unit == "GB":
            if unit == "B":
                return tr("traffic.bytes", value=val)
            return tr("traffic.size_kb", value=val, unit=unit) if unit == "KB" else tr("traffic.size_large", value=val, unit=unit)
        val /= 1024.0
    return tr("traffic.bytes", value=0)


class HeaderButton(QPushButton):
    def __init__(self, text="", icon_path=None, parent=None):
        super().__init__(parent)
        self.setFixedSize(38, 38)
        self.setCursor(CURSOR_HAND)

        if icon_path and os.path.exists(icon_path):
            self.setIcon(QIcon(icon_path))
            self.setIconSize(QSize(20, 20))
        else:
            self.setText(text)

        self.setStyleSheet(f"""
            QPushButton {{
                background-color: {COLOR_CARD};
                border: 1px solid {COLOR_BORDER};
                border-radius: 10px;
                color: #E2E8F0;
                font-size: 16px;
            }}
            QPushButton:hover {{
                background-color: #252F42;
                border-color: {COLOR_BORDER_HOVER};
            }}
            QPushButton:pressed {{
                background-color: #1B2434;
            }}
        """)


class TrafficGraphWidget(QWidget):
    """Đồ thị tốc độ download/upload mượt theo thời gian thực."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setFixedHeight(74)
        self.max_points = 40
        self.download_pts = deque([0.0] * self.max_points, maxlen=self.max_points)
        self.upload_pts = deque([0.0] * self.max_points, maxlen=self.max_points)
        self.max_val = 100.0  # thang đo, đơn vị KB/s

    def add_data(self, dl_kbs, ul_kbs):
        self.download_pts.append(max(dl_kbs, 0.0))
        self.upload_pts.append(max(ul_kbs, 0.0))
        highest = max(max(self.download_pts), max(self.upload_pts), 10.0)
        self.max_val = highest * 1.2
        self.update()

    def clear(self):
        self.download_pts = deque([0.0] * self.max_points, maxlen=self.max_points)
        self.upload_pts = deque([0.0] * self.max_points, maxlen=self.max_points)
        self.max_val = 100.0
        self.update()

    def _build_smooth_path(self, points, width, height, pad_top, pad_bottom):
        graph_h = max(height - pad_top - pad_bottom, 1.0)
        step = width / float(self.max_points - 1)
        coords = []
        for index, value in enumerate(points):
            x = index * step
            norm = min(value / self.max_val, 1.0) if self.max_val > 0 else 0.0
            y = height - pad_bottom - (norm * graph_h)
            coords.append(QPointF(x, y))

        path = QPainterPath()
        if not coords:
            return path
        path.moveTo(coords[0])
        for i in range(1, len(coords)):
            prev_pt = coords[i - 1]
            curr_pt = coords[i]
            mid_x = (prev_pt.x() + curr_pt.x()) * 0.5
            path.cubicTo(
                QPointF(mid_x, prev_pt.y()),
                QPointF(mid_x, curr_pt.y()),
                curr_pt,
            )
        return path

    def _draw_series(self, painter, points, color_hex, width, height,
                     pad_top, pad_bottom):
        path = self._build_smooth_path(points, width, height, pad_top, pad_bottom)

        fill = QPainterPath(path)
        fill.lineTo(width, height - pad_bottom)
        fill.lineTo(0, height - pad_bottom)
        fill.closeSubpath()

        gradient = QLinearGradient(0, pad_top, 0, height - pad_bottom)
        top = QColor(color_hex)
        top.setAlpha(68)
        bottom = QColor(color_hex)
        bottom.setAlpha(0)
        gradient.setColorAt(0.0, top)
        gradient.setColorAt(1.0, bottom)

        painter.setPen(PEN_NONE)
        painter.setBrush(QBrush(gradient))
        painter.drawPath(fill)

        pen = QPen(QColor(color_hex))
        pen.setWidth(2)
        painter.setPen(pen)
        painter.setBrush(QBrush(BRUSH_NONE))
        painter.drawPath(path)

    def paintEvent(self, event):
        painter = QPainter(self)
        painter.setRenderHint(RENDER_ANTIALIAS)

        width = float(self.width())
        height = float(self.height())
        pad_top = 18.0
        pad_bottom = 6.0
        graph_h = max(height - pad_top - pad_bottom, 1.0)

        # Lưới ngang nét đứt
        grid_pen = QPen(QColor(COLOR_GRID))
        grid_pen.setStyle(PEN_DASH)
        grid_pen.setWidth(1)
        painter.setPen(grid_pen)
        for ratio in (0.0, 0.5, 1.0):
            y = int(pad_top + graph_h * ratio)
            painter.drawLine(0, y, int(width), y)

        # Nhãn tốc độ đỉnh, định dạng đúng đơn vị
        peak_kbs = max(max(self.download_pts), max(self.upload_pts))
        painter.setPen(QColor(COLOR_TEXT_DIM))
        painter.setFont(QFont("Inter", 9))
        painter.drawText(
            QRectF(0, 0, width, 16), ALIGN_RIGHT,
            tr("traffic.peak", rate=format_rate(peak_kbs * 1024.0)),
        )

        if len(self.download_pts) >= 2:
            painter.save()
            painter.setClipRect(QRectF(0, pad_top - 2.0, width, graph_h + 4.0))
            self._draw_series(painter, self.download_pts, COLOR_GREEN,
                              width, height, pad_top, pad_bottom)
            self._draw_series(painter, self.upload_pts, COLOR_ORANGE,
                              width, height, pad_top, pad_bottom)
            painter.restore()

        painter.end()


class OfficialProfileCard(QFrame):
    """Khung card chính, viền đổi màu theo trạng thái kết nối."""

    BORDER_BY_STATE = {
        "CONNECTED": COLOR_GREEN,
        "CONNECTING": COLOR_AMBER,
        "CHALLENGE": COLOR_AMBER,
        "ERROR": COLOR_RED,
    }

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setObjectName("OfficialProfileCard")
        self.setSizePolicy(
            QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Minimum
        )
        self.set_state("DISCONNECTED")

    def set_state(self, state):
        border = self.BORDER_BY_STATE.get(state, COLOR_BORDER)
        self.setStyleSheet(f"""
            #OfficialProfileCard {{
                background-color: {COLOR_CARD};
                border-radius: 18px;
                border: 2px solid {border};
            }}
        """)


class StatusIconWidget(QWidget):
    """Ô icon cloud kèm chấm trạng thái (có hiệu ứng nhịp khi đang kết nối)."""

    BOX = 48
    BADGE = 14
    BADGE_RING = 4

    DOT_BY_STATE = {
        "CONNECTED": COLOR_GREEN,
        "CONNECTING": COLOR_AMBER,
        "CHALLENGE": COLOR_AMBER,
        "ERROR": COLOR_RED,
    }

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setFixedSize(self.BOX + self.BADGE_RING, self.BOX + self.BADGE_RING)
        self.state = "DISCONNECTED"
        self._pulse_phase = 0.0

        self._pulse_timer = QTimer(self)
        self._pulse_timer.setInterval(60)
        self._pulse_timer.timeout.connect(self._advance_pulse)

        cloud = asset("cloud.svg")
        self.cloud_pixmap = QIcon(cloud).pixmap(26, 26) if cloud else None

    def _advance_pulse(self):
        self._pulse_phase = (self._pulse_phase + 0.22) % (2.0 * math.pi)
        self.update()

    def set_state(self, state):
        if state == self.state:
            return
        self.state = state
        if state in ("CONNECTING", "CHALLENGE"):
            self._pulse_phase = 0.0
            if not self._pulse_timer.isActive():
                self._pulse_timer.start()
        else:
            self._pulse_timer.stop()
        self.update()

    def paintEvent(self, event):
        painter = QPainter(self)
        painter.setRenderHint(RENDER_ANTIALIAS)

        box = self.BOX
        painter.setPen(PEN_NONE)
        painter.setBrush(QBrush(QColor(COLOR_CARD_ALT)))
        painter.drawRoundedRect(0, 0, box, box, 12, 12)

        if self.cloud_pixmap and not self.cloud_pixmap.isNull():
            size = self.cloud_pixmap.width()
            offset = (box - size) // 2
            painter.drawPixmap(offset, offset, self.cloud_pixmap)

        dot = self.BADGE
        ring = self.BADGE_RING
        outer = dot + ring
        x = box - dot + (ring // 2)
        y = box - dot + (ring // 2)
        dot_color = self.DOT_BY_STATE.get(self.state, "#64748B")

        if self.state in ("CONNECTING", "CHALLENGE"):
            # Vòng sáng nhịp nhẹ quanh chấm cam
            alpha = int(45 + 75 * (0.5 + 0.5 * math.sin(self._pulse_phase)))
            halo = QColor(dot_color)
            halo.setAlpha(alpha)
            painter.setBrush(QBrush(halo))
            expand = 3
            painter.drawEllipse(
                x - (ring // 2) - expand,
                y - (ring // 2) - expand,
                outer + expand * 2,
                outer + expand * 2,
            )

        painter.setBrush(QBrush(QColor(COLOR_CARD)))
        painter.drawEllipse(x - (ring // 2), y - (ring // 2), outer, outer)

        painter.setBrush(QBrush(QColor(dot_color)))
        painter.drawEllipse(x, y, dot, dot)

        painter.end()


class BannerWidget(QFrame):
    """Banner thông báo có thể đóng tay và phân biệt mức độ."""

    STYLES = {
        "info": ("#132235", "#24476E", "#BAE6FD"),
        "warning": ("#2D2114", "#7A4A20", "#F5C08A"),
        "error": ("#2A151B", "#7F2330", "#FCA5A5"),
    }

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setObjectName("BannerWidget")
        self.tag = ""

        layout = QHBoxLayout(self)
        layout.setContentsMargins(12, 8, 8, 8)
        layout.setSpacing(8)

        self.text_lbl = QLabel("")
        self.text_lbl.setWordWrap(True)
        self.text_lbl.setSizePolicy(
            QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Minimum
        )

        self.close_btn = QPushButton("✕")
        self.close_btn.setFixedSize(22, 22)
        self.close_btn.setCursor(CURSOR_HAND)
        self.close_btn.setToolTip(tr('banner.close'))
        self.close_btn.clicked.connect(self.clear_banner)

        layout.addWidget(self.text_lbl, 1)
        layout.addWidget(self.close_btn, 0, ALIGN_CENTER)
        self.setVisible(False)

    def show_message(self, text, kind="warning", tag=""):
        if not text:
            self.clear_banner()
            return
        bg, border, fg = self.STYLES.get(kind, self.STYLES["warning"])
        self.tag = tag
        self.setStyleSheet(f"""
            #BannerWidget {{
                background-color: {bg};
                border: 1px solid {border};
                border-radius: 10px;
            }}
        """)
        self.text_lbl.setStyleSheet(
            f"font-size: 11px; color: {fg}; background: transparent;"
        )
        self.close_btn.setStyleSheet(f"""
            QPushButton {{
                background: transparent;
                border: none;
                border-radius: 6px;
                color: {fg};
                font-size: 11px;
                font-weight: bold;
                padding: 0px;
            }}
            QPushButton:hover {{
                background-color: rgba(255, 255, 255, 0.10);
            }}
        """)
        self.text_lbl.setText(text)
        self.setVisible(True)

    def clear_if_tag(self, tag):
        if self.isVisible() and self.tag == tag:
            self.clear_banner()

    def clear_banner(self):
        self.tag = ""
        self.text_lbl.clear()
        self.setVisible(False)


# --- Hộp thoại Dark Theme đồng bộ ---------------------------------------------

def _dialog_base_qss():
    return f"""
        QDialog {{
            background-color: {COLOR_BG};
        }}
        QWidget {{
            color: {COLOR_TEXT};
            font-family: 'Inter', 'Segoe UI', 'Ubuntu', sans-serif;
        }}
        QLabel {{
            background: transparent;
            color: {COLOR_TEXT};
            font-size: 13px;
        }}
        QFrame#DialogCard {{
            background-color: {COLOR_CARD};
            border: 1px solid {COLOR_BORDER};
            border-radius: 12px;
        }}
        QLineEdit {{
            background-color: {COLOR_CARD};
            border: 1px solid {COLOR_BORDER};
            border-radius: 10px;
            padding: 9px 12px;
            font-size: 14px;
            color: {COLOR_TEXT};
        }}
        QLineEdit:focus {{
            border: 1px solid {COLOR_ORANGE};
        }}
        QPushButton {{
            background-color: {COLOR_CARD};
            border: 1px solid {COLOR_BORDER};
            border-radius: 10px;
            padding: 8px 16px;
            font-size: 13px;
            font-weight: bold;
            color: {COLOR_TEXT};
            min-height: 20px;
        }}
        QPushButton:hover {{
            background-color: #252F42;
            border-color: {COLOR_BORDER_HOVER};
        }}
        QPushButton#PrimaryBtn {{
            background-color: {COLOR_ORANGE};
            border: none;
            color: #FFFFFF;
        }}
        QPushButton#PrimaryBtn:hover {{
            background-color: {COLOR_ORANGE_DARK};
        }}
        QPushButton#DangerBtn {{
            background-color: {COLOR_RED};
            border: none;
            color: #FFFFFF;
        }}
        QPushButton#DangerBtn:hover {{
            background-color: {COLOR_RED_DARK};
        }}
    """


class BaseDarkDialog(QDialog):
    """Nền chung cho mọi dialog trong app."""

    def __init__(self, title, parent=None, min_width=360):
        super().__init__(parent)
        self.setWindowTitle(title)
        self.setMinimumWidth(min_width)
        self.setStyleSheet(_dialog_base_qss())


class ThemedMessageDialog(BaseDarkDialog):
    """Thay thế QMessageBox với dark theme đồng bộ."""

    ICON_MAP = {
        "info": ("i", COLOR_INFO, "#132235"),
        "warning": ("!", COLOR_AMBER, "#2D2114"),
        "error": ("✕", COLOR_RED, "#2A151B"),
        "question": ("?", COLOR_ORANGE, "#2B1E12"),
    }

    def __init__(self, parent, title, body, kind="info",
                 confirm_text=None, cancel_text=None,
                 danger=False, default_cancel=False):
        super().__init__(title, parent=parent, min_width=370)
        self._confirmed = False

        root = QVBoxLayout(self)
        root.setContentsMargins(20, 18, 20, 18)
        root.setSpacing(16)

        head = QHBoxLayout()
        head.setSpacing(12)

        glyph, fg, bg = self.ICON_MAP.get(kind, self.ICON_MAP["info"])
        badge = QLabel(glyph)
        badge.setFixedSize(34, 34)
        badge.setAlignment(ALIGN_CENTER)
        badge.setStyleSheet(
            f"background-color: {bg}; color: {fg}; border: 1px solid {fg};"
            "border-radius: 17px; font-size: 15px; font-weight: bold;"
        )

        text_col = QVBoxLayout()
        text_col.setSpacing(6)
        title_lbl = QLabel(title)
        title_lbl.setStyleSheet(
            f"font-size: 15px; font-weight: bold; color: {COLOR_TEXT};"
        )
        body_lbl = QLabel(body)
        body_lbl.setWordWrap(True)
        body_lbl.setStyleSheet(
            f"font-size: 13px; color: {COLOR_TEXT_MUTED}; line-height: 1.4;"
        )
        text_col.addWidget(title_lbl)
        text_col.addWidget(body_lbl)

        head.addWidget(badge, 0, ALIGN_LEFT)
        head.addLayout(text_col, 1)
        root.addLayout(head)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(10)
        btn_row.addStretch()

        if cancel_text:
            cancel_btn = QPushButton(cancel_text)
            cancel_btn.setCursor(CURSOR_HAND)
            cancel_btn.clicked.connect(self.reject)
            btn_row.addWidget(cancel_btn)
            if default_cancel:
                cancel_btn.setDefault(True)

        ok_btn = QPushButton(confirm_text if confirm_text is not None else tr("button.close"))
        ok_btn.setCursor(CURSOR_HAND)
        ok_btn.setObjectName("DangerBtn" if danger else "PrimaryBtn")
        ok_btn.clicked.connect(self._on_confirm)
        if not default_cancel:
            ok_btn.setDefault(True)
        btn_row.addWidget(ok_btn)

        root.addLayout(btn_row)

    def _on_confirm(self):
        self._confirmed = True
        self.accept()

    @classmethod
    def info(cls, parent, title, body):
        dlg = cls(parent, title, body, kind="info", confirm_text=tr("button.ok"))
        dlg.exec()

    @classmethod
    def warning(cls, parent, title, body):
        dlg = cls(parent, title, body, kind="warning", confirm_text=tr("button.ok"))
        dlg.exec()

    @classmethod
    def error(cls, parent, title, body):
        dlg = cls(parent, title, body, kind="error", confirm_text=tr('button.close'))
        dlg.exec()

    @classmethod
    def confirm(cls, parent, title, body, confirm_text=None,
                cancel_text=None, danger=False, default_cancel=False):
        dlg = cls(
            parent, title, body, kind="question",
            confirm_text=confirm_text if confirm_text is not None else tr("button.confirm"),
            cancel_text=cancel_text if cancel_text is not None else tr("button.cancel"),
            danger=danger, default_cancel=default_cancel,
        )
        return dlg.exec() == QDialog.DialogCode.Accepted


class AboutDialog(BaseDarkDialog):
    """Hộp thoại Về ứng dụng đồng bộ dark theme và logo OpenVPN chuẩn."""

    def __init__(self, app_name, version, credit_text, qt_binding, parent=None):
        super().__init__(tr('about.title'), parent=parent, min_width=370)

        root = QVBoxLayout(self)
        root.setContentsMargins(22, 20, 22, 18)
        root.setSpacing(14)

        top = QHBoxLayout()
        top.setSpacing(14)

        logo_path = asset("app-icon/openvpn3-gui.svg")
        if logo_path:
            logo_lbl = QLabel()
            logo_lbl.setFixedSize(44, 44)
            logo_lbl.setAlignment(ALIGN_CENTER)
            logo_lbl.setPixmap(QIcon(logo_path).pixmap(40, 40))
            top.addWidget(logo_lbl)

        title_col = QVBoxLayout()
        title_col.setSpacing(3)
        name_lbl = QLabel(tr("about.name_version", name=app_name, version=version))
        name_lbl.setStyleSheet(
            f"font-size: 16px; font-weight: bold; color: {COLOR_TEXT};"
        )
        sub_lbl = QLabel(tr('about.subtitle'))
        sub_lbl.setStyleSheet(f"font-size: 12px; color: {COLOR_TEXT_MUTED};")
        credit_lbl = QLabel(credit_text)
        credit_lbl.setStyleSheet(f"font-size: 12px; color: {COLOR_ORANGE}; font-weight: 600;")

        title_col.addWidget(name_lbl)
        title_col.addWidget(sub_lbl)
        title_col.addWidget(credit_lbl)
        top.addLayout(title_col, 1)
        root.addLayout(top)

        info_card = QFrame()
        info_card.setObjectName("DialogCard")
        card_layout = QVBoxLayout(info_card)
        card_layout.setContentsMargins(14, 12, 14, 12)
        card_layout.setSpacing(6)

        for label_text in (
            tr("about.binding", binding=qt_binding),
            tr("about.backend"),
            tr('about.disclaimer'),
        ):
            lbl = QLabel(label_text)
            lbl.setWordWrap(True)
            lbl.setStyleSheet(f"font-size: 12px; color: {COLOR_TEXT_MUTED};")
            card_layout.addWidget(lbl)

        root.addWidget(info_card)

        btn_row = QHBoxLayout()
        btn_row.addStretch()
        close_btn = QPushButton(tr('button.close'))
        close_btn.setObjectName("PrimaryBtn")
        close_btn.setCursor(CURSOR_HAND)
        close_btn.clicked.connect(self.accept)
        btn_row.addWidget(close_btn)
        root.addLayout(btn_row)


class HelpDialog(BaseDarkDialog):
    """Hộp thoại Trợ giúp có bố cục rõ ràng và badge trạng thái keyring."""

    def __init__(self, keyring_ok, keyring_detail, parent=None):
        super().__init__(tr('help.title'), parent=parent, min_width=400)

        root = QVBoxLayout(self)
        root.setContentsMargins(22, 20, 22, 18)
        root.setSpacing(14)

        heading = QLabel(tr('help.heading'))
        heading.setStyleSheet(
            f"font-size: 15px; font-weight: bold; color: {COLOR_TEXT};"
        )
        root.addWidget(heading)

        steps_card = QFrame()
        steps_card.setObjectName("DialogCard")
        steps_layout = QVBoxLayout(steps_card)
        steps_layout.setContentsMargins(14, 12, 14, 12)
        steps_layout.setSpacing(8)

        for idx, text in enumerate((
            tr('help.import'),
            tr('help.credentials'),
            tr('help.connect'),
        ), start=1):
            row = QLabel(tr("help.step", index=idx, text=text))
            row.setWordWrap(True)
            row.setStyleSheet(f"font-size: 12px; color: {COLOR_TEXT};")
            steps_layout.addWidget(row)

        tip = QLabel(tr('help.tray'))
        tip.setWordWrap(True)
        tip.setStyleSheet(f"font-size: 11px; color: {COLOR_TEXT_DIM};")
        steps_layout.addWidget(tip)
        root.addWidget(steps_card)

        # Trạng thái keyring
        status_frame = QFrame()
        status_frame.setObjectName("KeyringStatusFrame")
        if keyring_ok:
            bg, border, fg = "#102820", "#1E6F50", "#6EE7B7"
            msg = tr('help.keyring_ok', p0=keyring_detail)
        else:
            bg, border, fg = "#2D2114", "#7A4A20", "#F5C08A"
            msg = (
                tr('help.keyring_unavailable', p0=keyring_detail)
            )
        status_frame.setStyleSheet(
            f"#KeyringStatusFrame {{ background-color: {bg}; border: 1px solid {border}; border-radius: 10px; }}"
        )
        s_layout = QVBoxLayout(status_frame)
        s_layout.setContentsMargins(12, 10, 12, 10)
        s_lbl = QLabel(msg)
        s_lbl.setWordWrap(True)
        s_lbl.setStyleSheet(f"font-size: 12px; color: {fg}; background: transparent;")
        s_layout.addWidget(s_lbl)
        root.addWidget(status_frame)

        btn_row = QHBoxLayout()
        btn_row.addStretch()
        close_btn = QPushButton(tr('button.understood'))
        close_btn.setObjectName("PrimaryBtn")
        close_btn.setCursor(CURSOR_HAND)
        close_btn.clicked.connect(self.accept)
        btn_row.addWidget(close_btn)
        root.addLayout(btn_row)


class CompressionDialog(BaseDarkDialog):
    """Hộp thoại chọn chế độ allow-compression cho profile."""

    OPTIONS = (
        ("no", 'compression.no_label',
         'compression.no_help'),
        ("asym", 'compression.asym_label',
         'compression.asym_help'),
        ("yes", 'compression.yes_label',
         'compression.yes_help'),
    )

    def __init__(self, profile, current_mode, parent=None):
        super().__init__(tr('compression.title'), parent=parent, min_width=400)
        self.selected_mode = None

        root = QVBoxLayout(self)
        root.setContentsMargins(20, 18, 20, 18)
        root.setSpacing(12)

        title = QLabel(tr('compression.profile_title', p0=profile))
        title.setStyleSheet(
            f"font-size: 15px; font-weight: bold; color: {COLOR_TEXT};"
        )
        subtitle = QLabel(
            tr('compression.explanation', p0=current_mode or tr("compression.default"))
        )
        subtitle.setWordWrap(True)
        subtitle.setStyleSheet(f"font-size: 12px; color: {COLOR_TEXT_MUTED};")
        root.addWidget(title)
        root.addWidget(subtitle)

        self._group = QButtonGroup(self)
        self._radios = {}
        current_key = (current_mode or "no").strip().lower()
        if current_key not in ("no", "asym", "yes"):
            current_key = "no"

        for mode, label, desc in self.OPTIONS:
            card = QFrame()
            card.setObjectName("DialogCard")
            c_layout = QVBoxLayout(card)
            c_layout.setContentsMargins(12, 10, 12, 10)
            c_layout.setSpacing(3)

            radio = QRadioButton(tr(label))
            radio.setCursor(CURSOR_HAND)
            radio.setStyleSheet(
                f"font-size: 13px; font-weight: bold; color: {COLOR_TEXT};"
            )
            if mode == current_key:
                radio.setChecked(True)
            self._group.addButton(radio)
            self._radios[mode] = radio

            desc_lbl = QLabel(tr(desc))
            desc_lbl.setWordWrap(True)
            desc_lbl.setStyleSheet(
                f"font-size: 11px; color: {COLOR_TEXT_MUTED}; padding-left: 22px;"
            )
            c_layout.addWidget(radio)
            c_layout.addWidget(desc_lbl)
            root.addWidget(card)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(10)
        btn_row.addStretch()

        cancel_btn = QPushButton(tr('button.cancel'))
        cancel_btn.setCursor(CURSOR_HAND)
        cancel_btn.clicked.connect(self.reject)

        apply_btn = QPushButton(tr('button.apply'))
        apply_btn.setObjectName("PrimaryBtn")
        apply_btn.setCursor(CURSOR_HAND)
        apply_btn.setDefault(True)
        apply_btn.clicked.connect(self._on_apply)

        btn_row.addWidget(cancel_btn)
        btn_row.addWidget(apply_btn)
        root.addLayout(btn_row)

    def _on_apply(self):
        for mode, radio in self._radios.items():
            if radio.isChecked():
                self.selected_mode = mode
                break
        self.accept()


class ChallengeDialog(BaseDarkDialog):
    """Hộp thoại nhập mã xác thực bổ sung (OTP / dynamic challenge)."""

    def __init__(self, label, visible, parent=None):
        super().__init__(tr('challenge.title'), parent=parent, min_width=360)
        self._visible_input = bool(visible)

        layout = QVBoxLayout(self)
        layout.setContentsMargins(20, 18, 20, 18)
        layout.setSpacing(12)

        heading = QLabel(tr('challenge.heading'))
        heading.setStyleSheet(
            f"font-size: 15px; font-weight: bold; color: {COLOR_TEXT};"
        )
        layout.addWidget(heading)

        prompt = QLabel(label or tr('challenge.prompt'))
        prompt.setWordWrap(True)
        prompt.setStyleSheet(f"font-size: 13px; color: {COLOR_TEXT_MUTED};")
        layout.addWidget(prompt)

        input_row = QHBoxLayout()
        input_row.setSpacing(8)
        self.input = QLineEdit()
        self.input.setFixedHeight(40)
        self.input.setPlaceholderText(tr('challenge.placeholder'))
        self.input.setEchoMode(ECHO_NORMAL if visible else ECHO_PASSWORD)
        self.input.returnPressed.connect(self.accept)
        input_row.addWidget(self.input, 1)

        if not visible:
            self._eye_btn = QPushButton()
            self._eye_btn.setFixedSize(40, 40)
            self._eye_btn.setCursor(CURSOR_HAND)
            self._eye_btn.setToolTip(tr('challenge.toggle'))
            self._eye_btn.clicked.connect(self._toggle_mask)
            self._update_eye()
            input_row.addWidget(self._eye_btn)

        layout.addLayout(input_row)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(10)
        btn_row.addStretch()

        cancel_btn = QPushButton(tr('button.cancel'))
        cancel_btn.setCursor(CURSOR_HAND)
        cancel_btn.clicked.connect(self.reject)

        ok_btn = QPushButton(tr('button.confirm'))
        ok_btn.setObjectName("PrimaryBtn")
        ok_btn.setCursor(CURSOR_HAND)
        ok_btn.setDefault(True)
        ok_btn.clicked.connect(self.accept)

        btn_row.addWidget(cancel_btn)
        btn_row.addWidget(ok_btn)
        layout.addLayout(btn_row)

        self.input.setFocus()

    def _toggle_mask(self):
        self._visible_input = not self._visible_input
        self.input.setEchoMode(ECHO_NORMAL if self._visible_input else ECHO_PASSWORD)
        self._update_eye()

    def _update_eye(self):
        icon_name = "eye-off.svg" if self._visible_input else "eye.svg"
        path = asset(icon_name)
        if path:
            self._eye_btn.setIcon(QIcon(path))
            self._eye_btn.setIconSize(QSize(18, 18))
            self._eye_btn.setText("")
        else:
            self._eye_btn.setText("✕" if self._visible_input else "👁")

    def value(self):
        return self.input.text()
