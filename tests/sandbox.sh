#!/bin/bash
# Chạy một lệnh trong môi trường tách hẳn khỏi phiên của người dùng: PipeWire, D-Bus, X11,
# clipboard, cài đặt và lịch sử riêng; không thiết bị audio thật, không gửi phím.
#   tests/sandbox.sh python3 tests/attack.py
# Lệnh nhận $BOX (thư mục tạm), $LAR (đường dẫn `lar`), và loa ảo `lar-out`, mic ảo `lar-mic`
# (phát tiếng vào sink `lar-feed` thì mic nghe thấy).
set -u
if [ -z "${BOX:-}" ]; then
    export BOX=$(mktemp -d) REAL_DATA=${XDG_DATA_HOME:-$HOME/.local/share}
    export LAR=${LAR:-$(realpath "$(dirname "$0")/../target/release/lar")}
    mkdir -p "$BOX"/{run,cfg/wireplumber/wireplumber.conf.d,state,data/listenandrepeak,cache}; chmod 700 "$BOX/run"
    ln -s "$REAL_DATA/listenandrepeak/models" "$BOX/data/listenandrepeak/models"
    echo 'wireplumber.profiles = { main = { hardware.audio = disabled, hardware.bluetooth = disabled, hardware.video-capture = disabled } }' \
        > "$BOX/cfg/wireplumber/wireplumber.conf.d/50-khong-phan-cung.conf"
    env -u WAYLAND_DISPLAY -u PIPEWIRE_REMOTE -u PULSE_SERVER LAR_NO_UINPUT=1 LAR_TEST_SINK=lar-out \
        XDG_RUNTIME_DIR="$BOX/run" XDG_CONFIG_HOME="$BOX/cfg" XDG_STATE_HOME="$BOX/state" \
        XDG_DATA_HOME="$BOX/data" dbus-run-session -- "$(realpath "$0")" "$@"
    r=$?; rm -rf "$BOX"; exit $r
fi
pids=(); trap 'kill "${pids[@]}" 2>/dev/null; wait 2>/dev/null' EXIT
pipewire >"$BOX/pw.log" 2>&1 & pids+=($!); echo $! > "$BOX/pipewire.pid"
sleep 0.4; wireplumber >"$BOX/wp.log" 2>&1 & pids+=($!)
exec 9<>"$BOX/xnum"; Xvfb -displayfd 9 -screen 0 1100x760x24 >/dev/null 2>&1 & pids+=($!)
for _ in $(seq 100); do [ -s "$BOX/xnum" ] && break; sleep 0.05; done; export DISPLAY=:$(head -1 "$BOX/xnum")
sleep 0.6
pw-cli -m create-node adapter '{ factory.name=support.null-audio-sink node.name=lar-out node.description=lar-out media.class=Audio/Sink audio.position=[FL FR] monitor.channel-volumes=false }' >/dev/null 2>&1 </dev/null & pids+=($!); echo $! > "$BOX/sink.pid"
pw-loopback -c 1 -m '[ MONO ]' --capture-props='media.class=Audio/Sink node.name=lar-feed' --playback-props='media.class=Audio/Source node.name=lar-mic node.description=lar-mic' >/dev/null 2>&1 & pids+=($!); echo $! > "$BOX/mic.pid"
sleep 0.5
"$@"
