#!/bin/bash
#
# Thêm apt repo chính thức của OpenVPN và cài openvpn3-client.
#
# Chạy MỘT LẦN trên mỗi máy TRƯỚC khi cài openvpn3-gui.
# Script này chạy lại nhiều lần không sao (idempotent) — máy nào đã có sẵn
# openvpn3 thì nó chỉ báo và thoát.
#
#   sudo ./setup-openvpn3-repo.sh
#
set -euo pipefail

KEYRING="/etc/apt/keyrings/openvpn.asc"
SOURCE_LIST="/etc/apt/sources.list.d/openvpn3.list"
REPO_URL="https://packages.openvpn.net/openvpn3/debian"

if [ "$(id -u)" -ne 0 ]; then
    echo "Cần quyền root. Chạy: sudo $0" >&2
    exit 1
fi

# --- Đã có sẵn thì thôi ------------------------------------------------------

if dpkg -s openvpn3-client >/dev/null 2>&1; then
    echo "openvpn3-client đã được cài:"
    dpkg -s openvpn3-client | grep -E "^Version" | sed 's/^/  /'
    echo "Không cần làm gì thêm."
    exit 0
fi

# --- Kiểm tra bản Ubuntu -----------------------------------------------------

CODENAME="$(. /etc/os-release && echo "${UBUNTU_CODENAME:-${VERSION_CODENAME:-}}")"
if [ -z "$CODENAME" ]; then
    echo "Không xác định được codename của Ubuntu." >&2
    exit 1
fi

echo "Ubuntu codename: $CODENAME"

# --- Thêm khoá GPG -----------------------------------------------------------

mkdir -p /etc/apt/keyrings

if [ -s "$KEYRING" ]; then
    echo "Khoá GPG đã có: $KEYRING"
else
    echo "Tải khoá GPG của OpenVPN..."
    curl -fsSL https://packages.openvpn.net/packages-repo.gpg -o "$KEYRING"
    chmod 644 "$KEYRING"
fi

# --- Thêm source list --------------------------------------------------------

LINE="deb [signed-by=$KEYRING] $REPO_URL $CODENAME main"

if [ -f "$SOURCE_LIST" ] && grep -qF "$REPO_URL" "$SOURCE_LIST"; then
    echo "Repo đã có trong $SOURCE_LIST"
else
    echo "$LINE" > "$SOURCE_LIST"
    chmod 644 "$SOURCE_LIST"
    echo "Đã ghi $SOURCE_LIST"
fi

# --- Cài đặt -----------------------------------------------------------------

echo "Cập nhật apt..."
apt-get update -qq

echo "Cài openvpn3-client..."
apt-get install -y openvpn3-client

echo
echo "Xong. Kiểm tra:"
openvpn3 version | head -2 | sed 's/^/  /'
echo
echo "Bước tiếp: sudo apt install ./openvpn3-gui_*.deb"
