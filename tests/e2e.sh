#!/bin/bash
# Thử daemon với loa ảo, mic ảo và X ảo. Không phát ra loa thật, không chạm clipboard thật.
# Không gửi phím (LAR_NO_UINPUT). Cách dùng: tests/e2e.sh <lar> <wav-tiếng-nói> <main|faults>
set -u
MODE=${3:-main}; [ $MODE = main ] && X=97 || X=96
LAR=$(realpath "$1"); WAV=$(realpath "$2"); T=$(mktemp -d)
export PIPEWIRE_RUNTIME_DIR=$XDG_RUNTIME_DIR
export XDG_CONFIG_HOME=$T/cfg XDG_STATE_HOME=$T/state XDG_DATA_HOME=${XDG_DATA_HOME:-$HOME/.local/share}
mkdir -p $T/run; chmod 700 $T/run
pids=()
trap 'kill "${pids[@]}" 2>/dev/null; wait 2>/dev/null; rm -rf "$T"' EXIT
node() { pw-cli -m create-node adapter "{ factory.name=support.null-audio-sink node.name=$1 node.description=$1 media.class=$2 audio.position=[$3] monitor.channel-volumes=false priority.session=1 priority.driver=1 }" >/dev/null 2>&1 </dev/null & pids+=($!); }
node lar-out-$MODE Audio/Sink "FL FR"
mkdir -p $T/cfg/listenandrepeak; echo "pinned_mic = 'lar-mic-$MODE'" > $T/cfg/listenandrepeak/config.toml
# Mic ảo: tiếng đưa vào sink lar-feed đi ra ở source lar-mic.
pw-loopback -c 1 -m '[ MONO ]' --capture-props="media.class=Audio/Sink node.name=lar-feed-$MODE priority.session=1" --playback-props="media.class=Audio/Source node.name=lar-mic-$MODE node.description=lar-mic-$MODE priority.session=1" >/dev/null 2>&1 & MIC=$!; pids+=($MIC)
say() { pw-cat -p --target lar-feed-$MODE -P '{ node.dont-fallback=true node.dont-reconnect=true }' "$WAV"; }
Xvfb :$X -screen 0 640x480x8 >/dev/null 2>&1 & pids+=($!)
sleep 1
env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS LAR_NO_UINPUT=1 DISPLAY=:$X XDG_RUNTIME_DIR=$T/run LAR_TEST_SINK=lar-out-$MODE "$LAR" daemon --no-hotkeys 2>"$T/log" & D=$!; pids+=($D)
lar() { XDG_RUNTIME_DIR=$T/run "$LAR" "$@"; }
get() { lar status | python3 -c "import json,sys; s=json.load(sys.stdin); print($1)"; }
until_() { for _ in $(seq 300); do [ "$(get "$1")" = "$2" ] && return 0; sleep 0.05; done; echo "HẾT GIỜ chờ $1 = $2"; return 1; }
t=$(date +%s%N); until_ "s['tts_ready'] and s['stt_ready']" True; echo "nạp model: $((($(date +%s%N)-t)/1000000)) ms; $(get "s['stt_backend']")"
echo "mic: $(get "[(m['id'],round(m['score']),m['active']) for m in s['mics']]")"
echo "RAM: $(awk '/VmRSS/{print int($2/1024)}' /proc/$D/status) MB; VRAM: $(nvidia-smi --query-compute-apps=pid,used_memory --format=csv,noheader 2>/dev/null | grep "^$D," | cut -d, -f2)"

if [ $MODE = main ]; then
echo "-- đọc text bôi đen"
for i in 1 2 3 4 5; do
  printf 'Đây là lần thử số %s, dùng machine learning và GPU để đọc text.' $i | DISPLAY=:$X xclip -selection primary
  sleep 0.2; lar speak; sleep 0.6; echo -n "$(get "s['state'], s['tts_first_audio_ms']") "
  s=$(date +%s%N); lar speak; until_ "s['state']" idle; echo "dừng sau $((($(date +%s%N)-s)/1000000)) ms (gồm CLI); $(get "s['tts_first_audio_ms']") ms tới mẫu đầu"
done
pw-record --target lar-out-$MODE -P stream.capture.sink=true --rate 48000 --channels 1 "$T/out.wav" & R=$!
sleep 0.5; lar speak "Hôm nay tôi học machine learning."; sleep 0.3; until_ "s['state']" idle; sleep 0.3; kill -INT $R; wait $R 2>/dev/null
python3 - "$T/out.wav" <<'P'
import sys,wave,array
b=open(sys.argv[1],'rb').read(); i=b.find(b'data')+8; w=wave.open(sys.argv[1]); 
x=array.array('h' if w.getsampwidth()==2 else 'i', b[i:i+(len(b)-i)//4*4]); m=2**(8*w.getsampwidth()-1)
print(f"audio thu từ loa ảo: {len(x)/48000:.2f} s, đỉnh {max(map(abs,x))/m:.2f}")
P

echo "-- nhập giọng nói"
for i in 1 2 3; do
  printf 'clipboard cũ' | DISPLAY=:$X xclip -selection clipboard
  lar dictate; sleep 0.3; say; lar dictate; sleep 0.05; until_ "s['state']" idle
  echo "$(get "s['stt_latency_ms'], s['last_error']") → $(DISPLAY=:$X xclip -o -selection clipboard)"
done
echo "-- đọc 30 lần"
for i in $(seq 30); do lar speak "Lần $i, dùng Transformer."; until_ "s['state']" idle; get "s['tts_first_audio_ms']"; done | sort -n | tr "\n" " "; echo
echo "RAM sau đó: $(awk '/VmRSS/{print int($2/1024)}' /proc/$D/status) MB"
echo "-- im lặng"; printf 'không đổi' | DISPLAY=:$X xclip -selection clipboard
lar dictate; sleep 2.5; lar dictate; sleep 0.5; until_ "s['state']" idle; echo "$(DISPLAY=:$X xclip -o -selection clipboard) | $(get "s['last_error']")"
sleep 6; a=$(awk '{print $14+$15}' /proc/$D/stat); sleep 10; b=$(awk '{print $14+$15}' /proc/$D/stat)
echo "CPU khi rảnh: $(python3 -c "print(($b-$a)/10)") % một nhân"
else
clip() { DISPLAY=:$X xclip -o -selection clipboard; }
echo "-- hai câu liền nhau, câu 2 bắt đầu ngay khi câu 1 dừng"
printf x | DISPLAY=:$X xclip -selection clipboard
lar dictate; sleep 0.2; say; lar dictate; lar dictate; echo "state: $(get "s['state']")"
say & W=$!; sleep 0.6; echo "câu 1: $(clip)"; printf x | DISPLAY=:$X xclip -selection clipboard
wait $W; lar dictate; sleep 0.1; until_ "s['state']" idle; echo "câu 2: $(clip)"; until_ "s['state']" idle
echo "-- đọc khi đang thu phải bị từ chối"
lar dictate; lar speak "không được đọc"; sleep 0.3; echo "state: $(get "s['state']")"
lar dictate; sleep 0.3; until_ "s['state']" idle
echo "-- mic câm 2,5 s, sau đó thu lại được"
lar dictate; sleep 2.5; lar dictate; sleep 0.3; echo "$(get "s['state'], s['last_error']")"
lar dictate; sleep 0.2; say; lar dictate; sleep 0.1; until_ "s['state']" idle; echo "thu lại: $(clip)"
echo "-- chép lại câu vừa nói"; printf x | DISPLAY=:$X xclip -selection clipboard; lar last; sleep 0.2; clip | wc -m
echo "-- rút mic khi đang thu"
lar dictate; sleep 0.3; echo "state: $(get "s['state']")"; kill $MIC; sleep 0.7; echo "state: $(get "s['state'], len([m for m in s['mics'] if 'faults' in m['id']])")"
lar dictate; sleep 0.3; echo "$(get "s['state'], s['last_error']")"
fi
echo "-- log"; grep -vE "cohere_v2|ggml|GLX|/bus|không hiện được" "$T/log"
