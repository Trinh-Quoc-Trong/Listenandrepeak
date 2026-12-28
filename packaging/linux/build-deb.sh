#!/bin/bash
# Tạo dist/listenandrepeak_<phiên bản>_amd64.deb, một gói cho Ubuntu 22.04 trở lên.
# Cần Docker: mọi thứ được build trong Ubuntu 22.04 (packaging/linux/build/Dockerfile).
set -euo pipefail
cd "$(dirname "$0")/../.."
P=packaging/linux; ID=io.github.listenandrepeak.App
if [ -z "${LAR_IN_DOCKER:-}" ]; then
    docker build -q -t lar-build $P/build >/dev/null
    C=${XDG_CACHE_HOME:-$HOME/.cache}/lar-build; mkdir -p "$C/registry" "$C/git" target/jammy
    exec docker run --rm --user "$(id -u):$(id -g)" -e LAR_IN_DOCKER=1 -e HOME=/tmp -e CARGO_TARGET_DIR=/src/target/jammy \
        -v "$PWD":/src -v "$C/registry":/opt/cargo/registry -v "$C/git":/opt/cargo/git -w /src lar-build $P/build-deb.sh
fi
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1); ARCH=$(dpkg --print-architecture)
cargo build --release --locked -p lar-daemon -p lar-ui
T=$CARGO_TARGET_DIR/release
R=$(mktemp -d); trap 'rm -rf "$R" "$R.w"' EXIT; chmod 755 "$R"
L=$R/usr/lib/listenandrepeak
install -Dm755 -t "$R/usr/bin" "$T/lar" "$T/lar-ui"
# Chỉ lấy file mang đúng tên mà trình nạp thư viện tìm, bỏ các bản sao khác tên.
for f in "$T"/lib/listenandrepeak/*.so* "$ORT_LIB_LOCATION"/libonnxruntime.so.1; do
    s=$(objdump -p "$f" | awk '/SONAME/{print $2}')
    [ -n "$s" ] && [ "$s" != "$(basename "$f")" ] || install -Dm644 -t "$L" "$f"
done
for f in libtranscribe.so.0.6 libggml-cpu-x64.so libggml-cpu-haswell.so libggml-vulkan.so libonnxruntime.so.1; do
    [ -f "$L/$f" ] || { echo "thiếu $f"; exit 1; }
done
strip --strip-unneeded "$L"/*
# File build ở đây phải chạy được trên bản Ubuntu cũ nhất.
for f in "$R"/usr/bin/* "$L"/*; do
    g=$(objdump -T "$f" | grep -oE 'GLIBC_2\.[0-9]+' | sort -Vu | tail -1)
    [ "$(printf '%s\nGLIBC_2.35\n' "$g" | sort -V | tail -1)" = GLIBC_2.35 ] || { echo "$f cần $g"; exit 1; }
done
install -Dm644 -t "$R/usr/lib/systemd/user" $P/app-$ID.service
install -Dm644 -t "$R/usr/lib/udev/rules.d" $P/70-listenandrepeak.rules
install -Dm644 -t "$R/usr/share/applications" $P/$ID.desktop
install -Dm644 crates/lar-ui/ui/icon.svg "$R/usr/share/icons/hicolor/scalable/apps/$ID.svg"
install -Dm644 -t "$R/usr/share/icons/hicolor/symbolic/apps" $P/icons/*.svg
install -Dm755 -t "$R/DEBIAN" $P/postinst $P/prerm
# dpkg-shlibdeps cần một thư mục có debian/control
mkdir -p "$R.w/debian"; touch "$R.w/debian/control"
DEPS=$(cd "$R.w" && dpkg-shlibdeps --ignore-missing-info -l"$L" -O "$R"/usr/bin/* "$L"/* 2>/dev/null | sed 's/^shlibs:Depends=//')
cat > "$R/DEBIAN/control" <<C
Package: listenandrepeak
Version: $V
Architecture: $ARCH
Maintainer: Listenandrepeak <noreply@localhost>
Depends: $DEPS, pipewire-pulse | pulseaudio, xwayland, libxkbcommon0, libwayland-client0, xdg-desktop-portal, libglib2.0-bin, systemd
Recommends: mesa-vulkan-drivers
Section: utils
Priority: optional
Installed-Size: $(du -sk "$R/usr" | cut -f1)
Description: Read selected text aloud and type by voice, fully offline
 Vietnamese and English text-to-speech and speech-to-text that run on this
 computer. Models are downloaded once, from the settings window.
C
mkdir -p dist; O=dist/listenandrepeak_${V}_$ARCH.deb
dpkg-deb --root-owner-group -Zxz -b "$R" "$O" >/dev/null; ls -lh "$O"; dpkg-deb -f "$O" Depends; dpkg-deb -c "$O" | awk '{print $3, $6}'
