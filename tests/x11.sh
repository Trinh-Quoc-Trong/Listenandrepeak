#!/bin/bash
# Chạy một lệnh trong phiên X11 ảo: tests/sandbox.sh tests/x11.sh python3 tests/hotkeys.py
export XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=${XDG_CURRENT_DESKTOP_X11:-openbox}; unset WAYLAND_DISPLAY
openbox >"$BOX/wm.log" 2>&1 & W=$!; trap 'kill $W' EXIT
xset r rate 500 30; sleep 0.5; "$@"
