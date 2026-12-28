#!/bin/bash
# Chạy một lệnh trong phiên GNOME ảo, tách hẳn khỏi phiên của người dùng: tests/gnome.sh <lệnh...>
# Phải nằm trong sandbox: tests/sandbox.sh tests/gnome.sh python3 tests/hotkeys.py
set -u
export XDG_CURRENT_DESKTOP=ubuntu:GNOME XDG_SESSION_TYPE=wayland GNOME_SHELL_SESSION_MODE=ubuntu
XVFB=$DISPLAY; unset DISPLAY
dbus-update-activation-environment XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME
gsettings set org.gnome.shell welcome-dialog-last-shown-version 999 2>/dev/null
gnome-shell --headless --unsafe-mode --virtual-monitor 1280x800 ${MONITOR2:+--virtual-monitor "$MONITOR2"} --wayland-display lar-wl >"$BOX/shell.log" 2>&1 & G=$!
trap 'kill $G 2>/dev/null; wait $G 2>/dev/null' EXIT
for _ in $(seq 100); do
  D=$(grep -oE "Using public X11 display :[0-9]+" "$BOX/shell.log" | grep -oE ":[0-9]+")
  [ -n "$D" ] && [ -S "$BOX/run/lar-wl" ] && break; sleep 0.1
done
export WAYLAND_DISPLAY=lar-wl DISPLAY=${D:-$XVFB}
export XAUTHORITY=$(ls "$BOX"/run/.mutter-Xwaylandauth.* 2>/dev/null | head -1)
dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY XAUTHORITY
# GNOME chưa có portal phím tắt (trước bản 48) thì phím tắt do gsd-media-keys giữ.
if ! grep -qs GlobalShortcuts /usr/share/xdg-desktop-portal/portals/gnome.portal; then
  /usr/libexec/gsd-media-keys >"$BOX/gsd.log" 2>&1 & M=$!; trap 'kill $M $G 2>/dev/null; wait $G 2>/dev/null' EXIT
fi
sleep 1; "$@"
