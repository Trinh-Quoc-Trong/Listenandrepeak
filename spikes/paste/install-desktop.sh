#!/bin/sh
# Người dùng chạy. Gỡ: rm ~/.local/share/applications/io.github.listenandrepeak.SpikePaste.desktop
set -eu
dir=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/io.github.listenandrepeak.SpikePaste.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Listenandrepeak paste (spike)
Exec=$dir/target/release/spike-paste
NoDisplay=true
EOF
echo "Chạy: systemd-run --user --pty --collect $dir/target/release/spike-paste shift-insert 5 2"
