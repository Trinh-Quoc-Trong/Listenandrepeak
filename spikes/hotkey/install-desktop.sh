#!/bin/sh
# Người dùng chạy. Tạo file .desktop để portal chấp nhận app id của spike.
# Gỡ: rm ~/.local/share/applications/io.github.listenandrepeak.SpikeHotkey.desktop
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/io.github.listenandrepeak.SpikeHotkey.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Listenandrepeak (spike)
Exec=$dir/target/release/spike-hotkey
NoDisplay=true
EOF
# Chạy trong unit riêng: terminal của VS Code (snap) làm portal nhận nhầm app id.
echo "Chạy: systemd-run --user --pty --collect $dir/target/release/spike-hotkey"
