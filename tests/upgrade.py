"""Phím GNOME tạo tay cho bản cũ (`lar speak`, `lar dictate`) được thay, và phím người dùng chọn được giữ:
tests/sandbox.sh tests/gnome.sh python3 tests/upgrade.py. Chỉ có nghĩa ở GNOME chưa có portal phím tắt."""
from box import *

S = "org.gnome.settings-daemon.plugins.media-keys"
P = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/"
g = lambda *a: subprocess.run(["gsettings", *a], capture_output=True, text=True, check=True).stdout.strip()
for n, cmd, key in (("custom0", "/usr/bin/lar speak", "<Control><Alt><Shift>s"), ("custom1", "/usr/bin/lar dictate", "<Super>F9"), ("custom2", "flameshot gui", "<Super>F8")):
    for k, v in (("name", n), ("command", cmd), ("binding", key)):
        g("set", f"{S}.custom-keybinding:{P}{n}/", k, v)
g("set", S, "custom-keybindings", str([f"{P}custom{i}/" for i in range(3)]))


def upgrade():
    for _ in range(2):  # chạy lại lần hai không được đổi gì thêm
        d = Daemon.__new__(Daemon)
        d.log_path = f"{BOX}/lar-{time.time_ns()}.log"
        d.p = subprocess.Popen([LAR, "daemon"], stderr=open(d.log_path, "w"))
        s = d.until(lambda s: len(s["hotkeys"]) == 2, 20)
        assert s["hotkeys"] == [["speak", "Ctrl + Alt + Shift + S"], ["dictate", "Super + F9"]], s["hotkeys"]
        have = g("get", S, "custom-keybindings")
        assert have == str([f"{P}custom2/", f"{P}listenandrepeak-speak/", f"{P}listenandrepeak-dictate/"]), have
        assert g("get", f"{S}.custom-keybinding:{P}listenandrepeak-dictate/", "command") == f"'{LAR} key dictate'"
        d.stop()


run([("nâng cấp phím GNOME cũ", upgrade)])
