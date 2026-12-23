#!/bin/sh
set -eu
. /etc/os-release
[ "$ID:$VERSION_ID" = ubuntu:24.04 ] || { echo "Cần Ubuntu 24.04" >&2; exit 1; }
dest="$HOME/.cache/ovpn3-gui-build/sysroot"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT HUP INT TERM
mkdir -p "$dest"
cd "$work"
# Danh sách gói cố định cho Ubuntu 24.04; phiên bản ghim từ APT Noble trên máy chuẩn ngày 21/12/2026.
packages='libgtk-3-dev=3.24.41-4ubuntu1.3 libwebkit2gtk-4.1-dev=2.52.6-0ubuntu0.24.04.2 libayatana-appindicator3-dev=0.5.93-1build3 libsoup-3.0-dev=3.4.4-5ubuntu0.11 libjavascriptcoregtk-4.1-dev=2.52.6-0ubuntu0.24.04.2 libglib2.0-dev=2.80.0-6ubuntu3.10 libgdk-pixbuf-2.0-dev=2.42.10+dfsg-3ubuntu3.4 libpango1.0-dev=1.52.1+ds-1ubuntu0.24.04.1 libatk1.0-dev=2.52.0-1build1 libatk-bridge2.0-dev=2.52.0-1build1 libcairo2-dev=1.18.0-3build1 libdbus-1-dev=1.14.10-4ubuntu4.2 libdbusmenu-glib-dev=18.10.20180917~bzr492+repack1-3.1ubuntu5 libdbusmenu-gtk3-dev=18.10.20180917~bzr492+repack1-3.1ubuntu5 libayatana-indicator3-dev=0.9.4-1build1 libayatana-ido3-dev=0.10.1-1build2 libharfbuzz-dev=8.3.0-2ubuntu0.1 libfreetype-dev=2.13.2+dfsg-1ubuntu0.2 libfontconfig-dev=2.15.0-1.1ubuntu2 libpixman-1-dev=0.42.2-1build1 libpng-dev=1.6.43-5ubuntu0.7 libx11-dev=2:1.8.7-1ubuntu0.1 libxext-dev=2:1.3.4-1build2 libxrender-dev=1:0.9.10-1.1ubuntu0.1 libxi-dev=2:1.8.1-1ubuntu0.2 libxrandr-dev=2:1.5.2-2build1 libxcursor-dev=1:1.2.1-1build1 libxfixes-dev=1:6.0.0-2build1 libxcomposite-dev=1:0.4.5-1build3 libxdamage-dev=1:1.1.6-1build1 libxinerama-dev=2:1.1.4-3build1 libepoxy-dev=1.5.10-1build1 libwayland-dev=1.22.0-2.1build1 libxkbcommon-dev=1.6.0-1build1 libgirepository1.0-dev=1.80.1-1 libgraphite2-dev=1.3.14-2ubuntu0.24.04.1 libfribidi-dev=1.0.13-3build1 libthai-dev=0.1.29-2build1 libdatrie-dev=0.2.13-3build1 libpcre2-dev=10.42-4ubuntu2.2 zlib1g-dev=1:1.3.dfsg-3.1ubuntu2.3 libmount-dev=2.39.3-9ubuntu6.7 libselinux1-dev=3.5-2ubuntu2.1 libblkid-dev=2.39.3-9ubuntu6.7 libsepol-dev=3.5-2build1 libffi-dev=3.4.6-1build1 libjpeg-dev=8c-2ubuntu11 libtiff-dev=4.5.1+git230720-4ubuntu2.7 libexpat1-dev=2.6.1-2ubuntu0.9'
apt-get download $packages
for archive in ./*.deb; do dpkg-deb -x "$archive" "$dest"; done
