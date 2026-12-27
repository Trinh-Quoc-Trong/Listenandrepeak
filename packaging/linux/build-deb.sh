#!/bin/bash
# Tạo dist/listenandrepeak_<phiên bản>_amd64.deb
set -euo pipefail
cd "$(dirname "$0")/../.."
P=packaging/linux; ID=io.github.listenandrepeak.App
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1); ARCH=$(dpkg --print-architecture)
cargo build --release -p lar-daemon -p lar-ui
R=$(mktemp -d); trap 'rm -rf "$R"' EXIT; chmod 755 "$R"
install -Dm755 -t "$R/usr/bin" target/release/lar target/release/lar-ui
install -Dm644 -t "$R/usr/lib/systemd/user" $P/app-$ID.service
install -Dm644 -t "$R/usr/lib/udev/rules.d" $P/70-listenandrepeak.rules
install -Dm644 -t "$R/usr/share/applications" $P/$ID.desktop
install -Dm644 crates/lar-ui/ui/icon.svg "$R/usr/share/icons/hicolor/scalable/apps/$ID.svg"
install -Dm644 -t "$R/usr/share/icons/hicolor/symbolic/apps" $P/icons/*.svg
install -Dm755 -t "$R/DEBIAN" $P/postinst $P/prerm
# dpkg-shlibdeps cần một thư mục có debian/control
mkdir -p "$R.w/debian"; trap 'rm -rf "$R" "$R.w"' EXIT; touch "$R.w/debian/control"
DEPS=$(cd "$R.w" && dpkg-shlibdeps -O "$R/usr/bin/lar" "$R/usr/bin/lar-ui" 2>/dev/null | sed 's/^shlibs:Depends=//')
cat > "$R/DEBIAN/control" <<C
Package: listenandrepeak
Version: $V
Architecture: $ARCH
Maintainer: Listenandrepeak <noreply@localhost>
Depends: $DEPS, pipewire, xwayland, libxkbcommon0, libwayland-client0, xdg-desktop-portal, systemd
Recommends: mesa-vulkan-drivers
Section: utils
Priority: optional
Installed-Size: $(du -sk "$R/usr" | cut -f1)
Description: Read selected text aloud and type by voice, fully offline
 Vietnamese and English text-to-speech and speech-to-text that run on this
 computer. Models are downloaded once, from the settings window.
C
mkdir -p dist; O=dist/listenandrepeak_${V}_$ARCH.deb
dpkg-deb --root-owner-group -Zxz -b "$R" "$O" >/dev/null; ls -lh "$O"; dpkg-deb -f "$O" Depends
