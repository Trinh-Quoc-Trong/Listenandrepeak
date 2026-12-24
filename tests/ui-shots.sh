#!/bin/bash
# Chụp 4 trang của cửa sổ trên màn hình X ảo: tests/ui-shots.sh <ảnh ra.png>
O=$(realpath -m "$1"); T=$(mktemp -d); mkdir -m700 "$T/run"; export PIPEWIRE_RUNTIME_DIR=$XDG_RUNTIME_DIR
Xvfb :98 -screen 0 800x560x24 >/dev/null 2>&1 & X=$!; sleep 0.7
E="env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS LAR_NO_UINPUT=1 DISPLAY=:98 XDG_RUNTIME_DIR=$T/run XDG_CONFIG_HOME=$T/c XDG_STATE_HOME=$T/s"
$E target/release/lar daemon --no-hotkeys 2>/dev/null & D=$!; sleep 5
for p in 0 1 2 3; do
  $E LAR_UI_TIMING=1 target/release/lar-ui $p & U=$!; sleep 1.6
  ffmpeg -v error -y -f x11grab -video_size 800x560 -i :98 -frames:v 1 "$T/$p.png"
  [ $p = 0 ] && awk '/VmRSS/{print "RAM cửa sổ:", int($2/1024), "MB"}' /proc/$U/status
  kill $U; wait $U 2>/dev/null
done
kill $D $X; wait 2>/dev/null
ffmpeg -v error -y -i "$T/0.png" -i "$T/1.png" -i "$T/2.png" -i "$T/3.png" -filter_complex "[0][1]hstack[a];[2][3]hstack[b];[a][b]vstack" "$O"; rm -rf "$T"
