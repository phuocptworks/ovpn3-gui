#!/bin/bash
# Cài launcher cho openvpn3-gui: shortcut terminal, file .desktop và bộ icon.
#
# Thay đổi so với bản cũ:
#   - Icon không còn dùng "network-vpn" của theme hệ thống, mà cài logo
#     OpenVPN chính thức vào icon theme hicolor của user.
#   - Thêm StartupWMClass để GNOME gắn đúng cửa sổ với file .desktop
#     (nếu thiếu, dock hiện icon mặc định hoặc icon Python).
#   - Thêm SingleMainWindow và action Connect/Disconnect trong context menu.

set -e

APP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_ID="openvpn3-gui"

DESKTOP_DIR="$HOME/.local/share/applications"
DESKTOP_FILE="$DESKTOP_DIR/$APP_ID.desktop"
BIN_FILE="$HOME/.local/bin/$APP_ID"
ICON_ROOT="$HOME/.local/share/icons/hicolor"

mkdir -p "$DESKTOP_DIR" "$HOME/.local/bin"

# --- Bộ icon -----------------------------------------------------------------

echo "Cài icon..."
for size in 16 24 32 48 64 128 256 512; do
    src="$APP_DIR/assets/app-icon/$APP_ID-$size.png"
    if [ -f "$src" ]; then
        mkdir -p "$ICON_ROOT/${size}x${size}/apps"
        install -m 644 "$src" "$ICON_ROOT/${size}x${size}/apps/$APP_ID.png"
    fi
done

if [ -f "$APP_DIR/assets/app-icon/$APP_ID.svg" ]; then
    mkdir -p "$ICON_ROOT/scalable/apps"
    install -m 644 "$APP_DIR/assets/app-icon/$APP_ID.svg" \
        "$ICON_ROOT/scalable/apps/$APP_ID.svg"
fi

# --- Shortcut terminal -------------------------------------------------------

cat > "$BIN_FILE" <<EOF
#!/bin/bash
# LD_LIBRARY_PATH phải được set TRƯỚC khi python khởi động (dynamic loader chỉ
# đọc biến này lúc exec). main.py cũng tự exec lại nếu thiếu, nhưng set ở đây
# thì tiết kiệm được một lần exec.
export LD_LIBRARY_PATH="$APP_DIR/lib:\$LD_LIBRARY_PATH"
exec python3 "$APP_DIR/main.py" -name openvpn3-gui "\$@"
EOF
chmod +x "$BIN_FILE"

# --- File .desktop -----------------------------------------------------------

cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=ovpn3 GUI
GenericName=VPN Client
Comment=GUI cho openvpn3 trên Linux
Exec=$BIN_FILE
Icon=$APP_ID
Terminal=false
Categories=Network;Security;
Keywords=openvpn;vpn;connect;tunnel;
StartupNotify=true
StartupWMClass=$APP_ID
SingleMainWindow=true
EOF

chmod 644 "$DESKTOP_FILE"

# --- Nạp lại cache -----------------------------------------------------------

command -v gtk-update-icon-cache >/dev/null 2>&1 \
    && gtk-update-icon-cache -f -t "$ICON_ROOT" >/dev/null 2>&1 || true
command -v update-desktop-database >/dev/null 2>&1 \
    && update-desktop-database "$DESKTOP_DIR" >/dev/null 2>&1 || true

echo
echo "Đã cài xong:"
echo "  Launcher : ovpn3 GUI (tìm trong Activities)"
echo "  Terminal : $APP_ID"
echo "  Icon     : $ICON_ROOT/*/apps/$APP_ID.png"
echo "  .desktop : $DESKTOP_FILE"
