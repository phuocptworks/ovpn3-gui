"""
Lớp tương thích Qt cho openvpn3-gui.

Chỉ hỗ trợ Qt 6. Thứ tự thử: PySide6 -> PyQt6.
Bản cũ thử PyQt5 trước nên app luôn chạy trên Qt 5.15 dù máy đã có Qt 6.11,
dẫn tới render font/icon kém và phải hack LD_LIBRARY_PATH.

Có thể ghim binding bằng biến môi trường OPENVPN3_GUI_QT_BINDING=pyqt6|pyside6.
Bản .deb ghim pyqt6 vì đó là binding lấy từ apt (python3-pyqt6), tránh trường
hợp máy có sẵn PySide6 cài bằng pip với phiên bản khác.

Toàn bộ module khác chỉ import từ đây, không import trực tiếp PySide6/PyQt6,
để không còn phải rẽ nhánh IS_QT5 rải rác khắp code.
"""

import os

_FORCED = os.environ.get("OPENVPN3_GUI_QT_BINDING", "").strip().lower()

if _FORCED in ("pyside6", "pyqt6"):
    _ORDER = (_FORCED,)
else:
    _ORDER = ("pyside6", "pyqt6")

QT_BINDING = ""
_LAST_ERROR = None

for _candidate in _ORDER:
    try:
        if _candidate == "pyside6":
            from PySide6.QtCore import (
                Qt, QTimer, QObject, QSize, QRectF, QPointF, QEvent,
                QEasingCurve, QPropertyAnimation, Signal,
            )
            from PySide6.QtGui import (
                QIcon, QFont, QFontDatabase, QPixmap, QColor, QPainter, QPen,
                QBrush, QPainterPath, QAction, QLinearGradient,
                QTextCursor, QTextCharFormat, QKeySequence, QShortcut,
            )
            from PySide6.QtWidgets import (
                QApplication, QMainWindow, QWidget, QVBoxLayout, QHBoxLayout,
                QGridLayout, QLabel, QComboBox, QLineEdit, QPushButton,
                QCheckBox, QRadioButton, QButtonGroup, QTextEdit, QFileDialog,
                QSystemTrayIcon, QMenu, QFrame, QMessageBox, QDialog,
                QDialogButtonBox, QSizePolicy, QGraphicsDropShadowEffect,
                QScrollArea,
            )
            from PySide6.QtSvg import QSvgRenderer
            from PySide6.QtNetwork import QLocalServer, QLocalSocket

            QT_BINDING = "PySide6"
        else:
            from PyQt6.QtCore import (
                Qt, QTimer, QObject, QSize, QRectF, QPointF, QEvent,
                QEasingCurve, QPropertyAnimation,
            )
            from PyQt6.QtCore import pyqtSignal as Signal
            from PyQt6.QtGui import (
                QIcon, QFont, QFontDatabase, QPixmap, QColor, QPainter, QPen,
                QBrush, QPainterPath, QAction, QLinearGradient,
                QTextCursor, QTextCharFormat, QKeySequence, QShortcut,
            )
            from PyQt6.QtWidgets import (
                QApplication, QMainWindow, QWidget, QVBoxLayout, QHBoxLayout,
                QGridLayout, QLabel, QComboBox, QLineEdit, QPushButton,
                QCheckBox, QRadioButton, QButtonGroup, QTextEdit, QFileDialog,
                QSystemTrayIcon, QMenu, QFrame, QMessageBox, QDialog,
                QDialogButtonBox, QSizePolicy, QGraphicsDropShadowEffect,
                QScrollArea,
            )
            from PyQt6.QtSvg import QSvgRenderer
            from PyQt6.QtNetwork import QLocalServer, QLocalSocket

            QT_BINDING = "PyQt6"

        break

    except ImportError as exc:
        _LAST_ERROR = exc
        continue

if not QT_BINDING:
    raise ImportError(
        "Cần PySide6 hoặc PyQt6 (Qt 6). Trên Ubuntu 24.04 cài bằng:\n"
        "    sudo apt install python3-pyqt6 python3-pyqt6.qtsvg\n"
        f"Lỗi cuối: {_LAST_ERROR}"
    )


# --- Hằng số enum dùng nhiều, gom lại cho gọn ---------------------------------

ALIGN_CENTER = Qt.AlignmentFlag.AlignCenter
ALIGN_LEFT = Qt.AlignmentFlag.AlignLeft
ALIGN_RIGHT = Qt.AlignmentFlag.AlignRight
ALIGN_VCENTER = Qt.AlignmentFlag.AlignVCenter

CURSOR_HAND = Qt.CursorShape.PointingHandCursor
PEN_NONE = Qt.PenStyle.NoPen
PEN_DASH = Qt.PenStyle.DashLine
BRUSH_NONE = Qt.BrushStyle.NoBrush
COLOR_TRANSPARENT = Qt.GlobalColor.transparent

ECHO_NORMAL = QLineEdit.EchoMode.Normal
ECHO_PASSWORD = QLineEdit.EchoMode.Password

FRAME_NONE = QFrame.Shape.NoFrame

RENDER_ANTIALIAS = QPainter.RenderHint.Antialiasing
RENDER_SMOOTH_PIXMAP = QPainter.RenderHint.SmoothPixmapTransform

TRAY_MSG_INFO = QSystemTrayIcon.MessageIcon.Information
TRAY_MSG_WARN = QSystemTrayIcon.MessageIcon.Warning


__all__ = [
    "QT_BINDING",
    # QtCore
    "Qt", "QTimer", "QObject", "QSize", "QRectF", "QPointF", "QEvent",
    "QEasingCurve", "QPropertyAnimation", "Signal",
    # QtGui
    "QIcon", "QFont", "QFontDatabase", "QPixmap", "QColor", "QPainter",
    "QPen", "QBrush", "QPainterPath", "QAction", "QLinearGradient",
    "QTextCursor", "QTextCharFormat", "QKeySequence", "QShortcut",
    # QtSvg
    "QSvgRenderer",
    # QtNetwork
    "QLocalServer", "QLocalSocket",
    # QtWidgets
    "QApplication", "QMainWindow", "QWidget", "QVBoxLayout", "QHBoxLayout",
    "QGridLayout", "QLabel", "QComboBox", "QLineEdit", "QPushButton",
    "QCheckBox", "QRadioButton", "QButtonGroup", "QTextEdit", "QFileDialog",
    "QSystemTrayIcon", "QMenu",
    "QFrame", "QMessageBox", "QDialog", "QDialogButtonBox", "QSizePolicy",
    "QGraphicsDropShadowEffect", "QScrollArea",
    # Enum gom sẵn
    "ALIGN_CENTER", "ALIGN_LEFT", "ALIGN_RIGHT", "ALIGN_VCENTER",
    "CURSOR_HAND", "PEN_NONE", "PEN_DASH", "BRUSH_NONE", "COLOR_TRANSPARENT",
    "ECHO_NORMAL", "ECHO_PASSWORD", "FRAME_NONE", "RENDER_ANTIALIAS",
    "RENDER_SMOOTH_PIXMAP", "TRAY_MSG_INFO", "TRAY_MSG_WARN",
]
