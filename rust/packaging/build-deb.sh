#!/bin/sh
# Đóng gói bản build Rust/Tauri của openvpn3-gui thành gói .deb amd64 (không cài đặt bằng dpkg -i).
set -eu

rust_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
repo_root=$(CDPATH= cd -- "$rust_root/.." && pwd)

pkg="openvpn3-gui"
maintainer="${MAINTAINER:-phuocptworks <phuocptworks@users.noreply.github.com>}"

version=$(awk '
    /^\[workspace\.package\]/ { in_ws = 1; next }
    /^\[/ { in_ws = 0 }
    in_ws && /^[[:space:]]*version[[:space:]]*=/ {
        sub(/^[^"]*"/, "")
        sub(/".*$/, "")
        print
        exit
    }
' "$rust_root/Cargo.toml")

if [ -z "$version" ]; then
    echo "LỖI: không đọc được version từ $rust_root/Cargo.toml" >&2
    exit 1
fi

target_dir="${CARGO_TARGET_DIR:-$rust_root/target}"
if [ "${1:-}" != "" ]; then
    binary=$1
else
    "$rust_root/packaging/build.sh" --release --features desktop,tauri/custom-protocol
    binary="$target_dir/release/$pkg"
fi

if [ ! -f "$binary" ]; then
    echo "LỖI: không tìm thấy binary: $binary" >&2
    exit 1
fi

if ! readelf -d "$binary" | grep -q 'Shared library: \[libwebkit2gtk-4\.1\.so'; then
    echo "LỖI: binary không liên kết với libwebkit2gtk-4.1.so" >&2
    exit 1
fi

work=$(mktemp -d)
shlib_work=""
trap 'rm -rf "$work" "$shlib_work"' EXIT HUP INT TERM

mkdir -p \
    "$work/DEBIAN" \
    "$work/usr/bin" \
    "$work/usr/lib/$pkg" \
    "$work/usr/share/applications" \
    "$work/usr/share/doc/$pkg" \
    "$work/usr/share/icons/hicolor/scalable/apps"

# Binary đã strip đặt tại /usr/lib/openvpn3-gui/openvpn3-gui
install -m 0755 "$binary" "$work/usr/lib/$pkg/$pkg"
strip --strip-unneeded --remove-section=.comment --remove-section=.note "$work/usr/lib/$pkg/$pkg"

# Launcher wrapper chỉ đặt WEBKIT_DISABLE_DMABUF_RENDERER=1 khi biến chưa được đặt
cat > "$work/usr/bin/$pkg" <<'LAUNCHER'
#!/bin/sh
WEBKIT_DISABLE_DMABUF_RENDERER="${WEBKIT_DISABLE_DMABUF_RENDERER:-1}"
export WEBKIT_DISABLE_DMABUF_RENDERER
exec /usr/lib/openvpn3-gui/openvpn3-gui "$@"
LAUNCHER
chmod 0755 "$work/usr/bin/$pkg"

# Desktop entry
cat > "$work/usr/share/applications/$pkg.desktop" <<'DESKTOP'
[Desktop Entry]
Version=1.0
Type=Application
Name=ovpn3-gui
GenericName=VPN Client
Comment=Desktop GUI for OpenVPN 3 on Linux
Exec=/usr/bin/openvpn3-gui
Icon=openvpn3-gui
Terminal=false
Categories=Network;Security;
Keywords=openvpn;vpn;connect;tunnel;
StartupNotify=true
StartupWMClass=openvpn3-gui
SingleMainWindow=true
DESKTOP
chmod 0644 "$work/usr/share/applications/$pkg.desktop"
desktop-file-validate "$work/usr/share/applications/$pkg.desktop"

# App icons
icon_src="$repo_root/assets/app-icon"
for size in 16 24 32 48 64 128 256 512; do
    if [ -f "$icon_src/$pkg-$size.png" ]; then
        mkdir -p "$work/usr/share/icons/hicolor/${size}x${size}/apps"
        install -m 0644 "$icon_src/$pkg-$size.png" \
            "$work/usr/share/icons/hicolor/${size}x${size}/apps/$pkg.png"
    fi
done
if [ -f "$icon_src/$pkg.svg" ]; then
    install -m 0644 "$icon_src/$pkg.svg" \
        "$work/usr/share/icons/hicolor/scalable/apps/$pkg.svg"
fi

# Documentation, copyright & Debian changelog
install -m 0644 "$repo_root/README.md" "$work/usr/share/doc/$pkg/README.md"

cat > "$work/usr/share/doc/$pkg/copyright" <<'COPYRIGHT'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: openvpn3-gui
Source: https://github.com/phuocptworks/ovpn3-gui

Files: *
Copyright: 2026 phuocptworks
License: MIT
 Permission is hereby granted, free of charge, to any person obtaining a copy
 of this software and associated documentation files (the "Software"), to deal
 in the Software without restriction, including without limitation the rights
 to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 copies of the Software, and to permit persons to whom the Software is
 furnished to do so, subject to the following conditions:
 .
 The above copyright notice and this permission notice shall be included in all
 copies or substantial portions of the Software.
 .
 THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 SOFTWARE.
COPYRIGHT
chmod 0644 "$work/usr/share/doc/$pkg/copyright"

{
    printf '%s (%s) noble; urgency=medium\n\n' "$pkg" "$version"
    printf '  * Show a rejected OTP or password in the open form and let the user retype it.\n'
    printf '  * Offer the saved password after two OTP rejections; never resend it unasked.\n'
    printf '  * List the sites that need a VPN so their names resolve through it.\n'
    printf '  * Show pending authentication outside the home screen.\n'
    printf '  * Sửa số ít cho sáu nhãn UI và số phiên trên tray tiếng Anh.\n'
    printf '  * Chờ configmgr tải profile trước khi xóa hoặc bật nén từ máy chủ.\n'
    printf '  * Fix Settings and log switches ignoring clicks on their tracks.\n'
    printf '  * Report failed and dropped connections; recognise sessions that are gone.\n'
    printf '  * Allow server compression automatically for profiles that declare it.\n'
    printf '  * Name the VPN that shares a server; refuse empty sign-in fields.\n'
    printf '  * Poll VPN state without signals; explain waiting sessions.\n'
    printf '  * Fix disconnect retry, configmgr idle handling, and review findings.\n'
    printf '  * Clean up rejected sessions and refine OTP password suspicion rules.\n'
    printf '  * Edit saved VPN credentials from profile details.\n'
    printf '  * Native Rust/Tauri desktop GUI for OpenVPN 3 on Linux.\n'
    printf '  * Notify when a running 1.x instance or a missing service stops startup.\n'
    printf '  * Raise the minimum window height and hide empty tray session rows.\n'
    printf '  * Shorten interface text, redraw the checkbox, explain slow connections.\n'
    printf '\n -- %s  %s\n' "$maintainer" "$(date -R)"
} | gzip -9n > "$work/usr/share/doc/$pkg/changelog.Debian.gz"
chmod 0644 "$work/usr/share/doc/$pkg/changelog.Debian.gz"

# Normalize directory permissions
find "$work" -type d -exec chmod 0755 {} +

# Maintainer preinst: strictly on upgrade, clean stale Python 1.0.0 __pycache__/*.pyc under /opt/openvpn3-gui only
cat > "$work/DEBIAN/preinst" <<'PREINST'
#!/bin/sh
set -e

case "${1:-}" in
    upgrade)
        if [ -d /opt/openvpn3-gui ]; then
            find /opt/openvpn3-gui -type d -name '__pycache__' -exec rm -rf {} + 2>/dev/null || true
            find /opt/openvpn3-gui -type f -name '*.pyc' -delete 2>/dev/null || true
        fi
        ;;
esac

exit 0
PREINST
chmod 0755 "$work/DEBIAN/preinst"

# Compute shared library dependencies dynamically with dpkg-shlibdeps
shlib_work=$(mktemp -d)
mkdir -p "$shlib_work/debian"
cat > "$shlib_work/debian/control" <<SHLIBCTL
Source: $pkg

Package: $pkg
Architecture: amd64
SHLIBCTL

shlibs_depends=$(
    cd "$shlib_work"
    dpkg-shlibdeps -O "$work/usr/lib/$pkg/$pkg" 2>/dev/null | sed -n 's/^shlibs:Depends=//p'
)
if [ -z "$shlibs_depends" ]; then
    echo "LỖI: dpkg-shlibdeps không tính được shlibs:Depends cho $pkg" >&2
    exit 1
fi

runtime_depends="xdg-desktop-portal, openvpn3-client"
case ", $shlibs_depends," in
    *", libayatana-appindicator3-1"*) ;;
    *) runtime_depends="libayatana-appindicator3-1, $runtime_depends" ;;
esac

# md5sums & control
(
    cd "$work"
    find usr -type f | LC_ALL=C sort | xargs md5sum > DEBIAN/md5sums
)
chmod 0644 "$work/DEBIAN/md5sums"

installed_size=$(du -sk "$work/usr" | awk '{print $1}')

cat > "$work/DEBIAN/control" <<CONTROL
Package: $pkg
Version: $version
Architecture: amd64
Section: net
Priority: optional
Maintainer: $maintainer
Installed-Size: $installed_size
Depends: $shlibs_depends, $runtime_depends
Recommends: xdg-desktop-portal-gnome | xdg-desktop-portal-gtk, gnome-keyring
Description: Desktop GUI for OpenVPN 3 on Linux
 Unofficial desktop graphical client for openvpn3-client over D-Bus.
 Supports profile management, real-time throughput charts, system keyring
 credential storage, multi-session status, and system tray integration.
CONTROL
chmod 0644 "$work/DEBIAN/control"

out_dir="${DEB_OUT_DIR:-$target_dir/package}"
mkdir -p "$out_dir"
out_deb="$out_dir/${pkg}_${version}_amd64.deb"
rm -f "$out_deb"

dpkg-deb --root-owner-group --build "$work" "$out_deb"

echo "=== dpkg-deb -I ==="
dpkg-deb -I "$out_deb"

echo "=== dpkg-deb -c ==="
dpkg-deb -c "$out_deb"

echo "=== lintian ==="
lintian_status=0
lintian_out=$(lintian "$out_deb" 2>&1) || lintian_status=$?
if [ -n "$lintian_out" ]; then
    printf '%s\n' "$lintian_out"
else
    echo "(no lintian issues)"
fi

if printf '%s\n' "$lintian_out" | grep -q '^E:'; then
    echo "LỖI: lintian phát hiện lỗi mức E:" >&2
    exit 1
fi
if [ "$lintian_status" -ne 0 ] && ! printf '%s\n' "$lintian_out" | grep -q '^[WE]:'; then
    echo "LỖI: lintian thoát với mã $lintian_status" >&2
    exit "$lintian_status"
fi

echo "Đã tạo gói hợp lệ: $out_deb"
