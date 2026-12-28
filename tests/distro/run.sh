#!/bin/bash
# Chạy một lệnh trong Ubuntu <bản>, sau khi cài file .deb trong dist/ bằng apt:
#   tests/distro/run.sh 24.04 tests/sandbox.sh python3 tests/basic.py <wav>
# Đặt GPU=0 để thử máy không có GPU. Model lấy từ máy này, chỉ đọc.
set -euo pipefail
cd "$(dirname "$0")/../.."
V=$1; shift
DEB=${DEB:-$(ls -t dist/*.deb | head -1)}
docker image inspect "lar-test:$V" >/dev/null 2>&1 || docker build -q --build-arg "V=$V" -t "lar-test:$V" tests/distro >/dev/null
G=(); [ "${GPU:-1}" = 0 ] || G=(--gpus all -e NVIDIA_DRIVER_CAPABILITIES=all)
exec docker run --rm --init "${G[@]}" --shm-size 1g -v "$PWD":/src:ro \
    -v "${XDG_DATA_HOME:-$HOME/.local/share}/listenandrepeak/models":/home/t/.local/share/listenandrepeak/models:ro -w /src "lar-test:$V" bash -c '
    apt-get install -y --no-install-recommends "./'"$DEB"'" >/tmp/apt.log 2>&1 || { tail -20 /tmp/apt.log; exit 9; }
    chown t /home/t /home/t/.local /home/t/.local/share 2>/dev/null
    # GNOME Shell cần system bus, và sẽ gọi systemd-logind (không có ở đây) nếu thấy thư mục seats.
    rm -rf /run/systemd/seats; mkdir -p /run/dbus; dbus-daemon --system --fork 2>/dev/null
    exec setpriv --reuid 1000 --regid 1000 --clear-groups env HOME=/home/t USER=t LAR=/usr/bin/lar PYTHONDONTWRITEBYTECODE=1 "$@"' _ "$@"
