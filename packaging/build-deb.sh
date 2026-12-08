#!/bin/bash
#
# Đóng gói openvpn3-gui thành file .deb cho Ubuntu 24.04.
#
#   ./packaging/build-deb.sh            # dùng version mặc định
#   VERSION=1.0.1 ./packaging/build-deb.sh
#
# Kết quả: dist/openvpn3-gui_<version>_all.deb
#
set -euo pipefail

# Số phiên bản lấy từ APP_VERSION trong main.py -> chỉ sửa một chỗ.
# Vẫn ghi đè được: VERSION=1.2.0 ./packaging/build-deb.sh
_SRC_MAIN="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/main.py"
APP_VERSION="$(sed -n 's/^APP_VERSION[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$_SRC_MAIN" | head -1)"
if [ -z "$APP_VERSION" ]; then
    echo "LỖI: không đọc được APP_VERSION trong main.py" >&2
    exit 1
fi
VERSION="${VERSION:-$APP_VERSION}"
if [ "$VERSION" != "$APP_VERSION" ]; then
    echo "CẢNH BÁO: VERSION=$VERSION khác APP_VERSION=$APP_VERSION trong main.py" >&2
fi
PKG="openvpn3-gui"
MAINTAINER="${MAINTAINER:-phuocptworks <phuocptworks@users.noreply.github.com>}"

SRC_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="$SRC_DIR/build/${PKG}_${VERSION}"
DIST_DIR="$SRC_DIR/dist"

APP_ROOT="$BUILD_DIR/opt/$PKG"
ICON_ROOT="$BUILD_DIR/usr/share/icons/hicolor"

echo "Đóng gói $PKG $VERSION"
echo "  nguồn : $SRC_DIR"
echo "  build : $BUILD_DIR"

rm -rf "$BUILD_DIR"
mkdir -p "$APP_ROOT" "$DIST_DIR" \
         "$BUILD_DIR/DEBIAN" \
         "$BUILD_DIR/usr/bin" \
         "$BUILD_DIR/usr/share/applications" \
         "$BUILD_DIR/usr/share/doc/$PKG" \
         "$ICON_ROOT/scalable/apps"

# --- Mã nguồn ----------------------------------------------------------------

for f in main.py qt_compat.py config_store.py secret_store.py \
         openvpn_wrapper.py ui_widgets.py i18n.py textutil.py; do
    install -m 644 "$SRC_DIR/$f" "$APP_ROOT/$f"
done

mkdir -p "$APP_ROOT/i18n"
for lang in en vi; do
    install -m 644 "$SRC_DIR/i18n/$lang.json" "$APP_ROOT/i18n/$lang.json"
done

# --- Assets ------------------------------------------------------------------
# Cố tình KHÔNG đóng gói:
#   lib/          -> libxcb-cursor0 lấy từ apt, không cần bản đi kèm
#   assets/tray/  -> icon ổ khóa + CRT của openvpn-gui, quá cũ, không dùng
#   _review/      -> ảnh và script test
#   backup_*/     -> bản gốc trước khi sửa

# Không đóng gói: logo vẽ tay của bản cũ, và 2 sơ đồ construction của brand
# guide (chỉ để tham khảo khi thiết kế, app không đọc tới).
EXCLUDE_NAMES="openvpn-logo-antigravity-backup.svg openvpn-mark.svg openvpn-wordmark.svg"

is_excluded() {
    for name in $EXCLUDE_NAMES; do
        [ "$1" = "$name" ] && return 0
    done
    return 1
}

mkdir -p "$APP_ROOT/assets"
for f in "$SRC_DIR"/assets/*.svg; do
    [ -f "$f" ] || continue
    is_excluded "$(basename "$f")" && continue
    install -m 644 "$f" "$APP_ROOT/assets/"
done

for sub in brand fonts app-icon; do
    [ -d "$SRC_DIR/assets/$sub" ] || continue
    mkdir -p "$APP_ROOT/assets/$sub"
    for f in "$SRC_DIR/assets/$sub"/*; do
        [ -f "$f" ] || continue
        is_excluded "$(basename "$f")" && continue
        install -m 644 "$f" "$APP_ROOT/assets/$sub/"
    done
done

# --- Icon vào icon theme hệ thống -------------------------------------------

for size in 16 24 32 48 64 128 256 512; do
    src="$SRC_DIR/assets/app-icon/$PKG-$size.png"
    if [ -f "$src" ]; then
        mkdir -p "$ICON_ROOT/${size}x${size}/apps"
        install -m 644 "$src" "$ICON_ROOT/${size}x${size}/apps/$PKG.png"
    fi
done

if [ -f "$SRC_DIR/assets/app-icon/$PKG.svg" ]; then
    install -m 644 "$SRC_DIR/assets/app-icon/$PKG.svg" \
        "$ICON_ROOT/scalable/apps/$PKG.svg"
fi

# --- Launcher ----------------------------------------------------------------

cat > "$BUILD_DIR/usr/bin/$PKG" <<'LAUNCHER'
#!/bin/sh
# Ghim PyQt6 (bản từ apt). Nếu máy có PySide6 cài bằng pip với phiên bản khác,
# app vẫn chạy đúng binding đã được kiểm thử.
OPENVPN3_GUI_QT_BINDING="${OPENVPN3_GUI_QT_BINDING:-pyqt6}"
export OPENVPN3_GUI_QT_BINDING
# "-name openvpn3-gui" la co cua Qt tren X11: no dat WM_CLASS instance.
# setDesktopFileName() trong code CHI co tac dung tren Wayland, nen thieu
# co nay thi WM_CLASS thanh "main.py" va GNOME khong khop duoc voi
# StartupWMClass trong file .desktop -> dock hien icon sai.
exec python3 /opt/openvpn3-gui/main.py -name openvpn3-gui "$@"
LAUNCHER
chmod 755 "$BUILD_DIR/usr/bin/$PKG"

# --- File .desktop -----------------------------------------------------------

cat > "$BUILD_DIR/usr/share/applications/$PKG.desktop" <<DESKTOP
[Desktop Entry]
Version=1.0
Type=Application
Name=ovpn3 GUI
GenericName=VPN Client
Comment=GUI cho openvpn3 trên Linux
Exec=/usr/bin/$PKG
Icon=$PKG
Terminal=false
Categories=Network;Security;
Keywords=openvpn;vpn;connect;tunnel;
StartupNotify=true
StartupWMClass=$PKG
SingleMainWindow=true
DESKTOP
chmod 644 "$BUILD_DIR/usr/share/applications/$PKG.desktop"

# --- Tài liệu và bản quyền ---------------------------------------------------

[ -f "$SRC_DIR/README.md" ] && install -m 644 "$SRC_DIR/README.md" \
    "$BUILD_DIR/usr/share/doc/$PKG/README.md"

cat > "$BUILD_DIR/usr/share/doc/$PKG/copyright" <<'COPYRIGHT'
ovpn3 GUI (gói openvpn3-gui) — giao diện không chính thức cho openvpn3 trên Linux
https://github.com/phuocptworks/ovpn3-gui

Đây KHÔNG phải sản phẩm của OpenVPN Inc. OpenVPN là nhãn hiệu của OpenVPN Inc.

Thành phần đi kèm và giấy phép:

  assets/fonts/Inter-*.ttf
      Font Inter, SIL Open Font License 1.1
      Toàn văn: assets/fonts/Inter-LICENSE.txt

  assets/app-icon/*
      Icon [•] của ovpn3 GUI, vẽ riêng cho app.

  assets/*.svg (menu, help, eye, cloud, download, upload)
      Feather Icons, MIT License

Phần mã nguồn của app: MIT License, Copyright (c) 2026 phuocptworks.
COPYRIGHT
chmod 644 "$BUILD_DIR/usr/share/doc/$PKG/copyright"

{
  printf '%s (%s) noble; urgency=medium\n\n' "$PKG" "$VERSION"
  printf '  * Nang cap UI/UX: sua loi de layout khi bao loi, an do thi rong khi\n'
  printf '    chua ket noi, ErrorCallout trong card va dong bo dark-theme dialog.\n'
  printf '  * Khoa doi profile & thu gon form dang nhap khi dang ket noi.\n'
  printf '  * Tu thich ung profile cert-only, fallback hoi user/pass khi can.\n'
  printf '  * Keo tha file .ovpn, phim tat, to mau & thu gon log, nut Copy.\n'
  printf '  * Do thi traffic muot, hien tong dung luong phien va interface tun.\n'
  printf '\n -- %s  %s\n' "$MAINTAINER" "$(date -R)"
} | gzip -9n > "$BUILD_DIR/usr/share/doc/$PKG/changelog.Debian.gz"
chmod 644 "$BUILD_DIR/usr/share/doc/$PKG/changelog.Debian.gz"

# --- Metadata gói ------------------------------------------------------------

INSTALLED_SIZE=$(du -sk "$BUILD_DIR" | cut -f1)

cat > "$BUILD_DIR/DEBIAN/control" <<CONTROL
Package: $PKG
Version: $VERSION
Section: net
Priority: optional
Architecture: all
Maintainer: $MAINTAINER
Installed-Size: $INSTALLED_SIZE
Depends: python3 (>= 3.12),
 python3-pyqt6,
 python3-pyqt6.qtsvg,
 python3-dbus,
 python3-gi,
 python3-keyring,
 python3-secretstorage,
 libxcb-cursor0,
 qt6-gtk-platformtheme,
 openvpn3-client
Recommends: gnome-keyring
Description: ovpn3 GUI - giao dien cho openvpn3 tren Linux
 Giao dien do hoa cho openvpn3-client, giao tiep qua D-Bus API.
 .
 Tinh nang:
  * Ket noi / ngat ket noi theo profile .ovpn da import
  * Do thi luu luong theo thoi gian thuc, dong ho thoi gian ket noi
  * Mat khau chi luu trong keyring he thong, khong bao gio ghi plaintext
  * Ho tro xac thuc bo sung (OTP / dynamic challenge)
  * Icon tray doi mau theo trang thai ket noi
  * Xoa profile da import, co xac nhan truoc
  * Tu nhan session VPN dang chay khi mo app hoac khi bat tu terminal
  * Tu dong tuong thich profile cu (nen comp-lzo; ha bao mat chi khi nguoi dung cho phep)
 .
 https://github.com/phuocptworks/ovpn3-gui
 .
 Day khong phai san pham cua OpenVPN Inc.
CONTROL

# --- postinst ----------------------------------------------------------------

cat > "$BUILD_DIR/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e

if [ "$1" = "configure" ]; then
    # Biên dịch bytecode để khởi động nhanh hơn (thư mục /opt chỉ root ghi được)
    python3 -m compileall -q /opt/openvpn3-gui >/dev/null 2>&1 || true

    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
    fi

    if ! command -v openvpn3 >/dev/null 2>&1; then
        echo "CANH BAO: khong tim thay lenh openvpn3." >&2
        echo "Chay setup-openvpn3-repo.sh de cai openvpn3-client." >&2
    fi
fi

exit 0
POSTINST
chmod 755 "$BUILD_DIR/DEBIAN/postinst"

# --- postrm ------------------------------------------------------------------

cat > "$BUILD_DIR/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e

if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
    find /opt/openvpn3-gui -name __pycache__ -type d -exec rm -rf {} + 2>/dev/null || true
    rmdir /opt/openvpn3-gui 2>/dev/null || true

    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
    fi
fi

# Cau hinh nguoi dung o ~/.config/openvpn3-gui va mat khau trong keyring
# duoc giu lai co y, de cai lai khong mat thong tin dang nhap.

exit 0
POSTRM
chmod 755 "$BUILD_DIR/DEBIAN/postrm"

# --- Đóng gói ----------------------------------------------------------------

find "$BUILD_DIR" -type d -exec chmod 755 {} +
DEB="$DIST_DIR/${PKG}_${VERSION}_all.deb"
rm -f "$DEB"
dpkg-deb --build --root-owner-group "$BUILD_DIR" "$DEB" >/dev/null

echo
echo "Đã tạo: $DEB"
ls -lh "$DEB" | awk '{print "  dung lượng:", $5}'
echo
echo "Kiểm tra nhanh:"
dpkg-deb --info "$DEB" | sed -n '2,12p' | sed 's/^/  /'
