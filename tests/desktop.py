#!/usr/bin/env python3
"""Notifications, the tray, `--talk` and closing the window, in the real app but away from the real desktop.

The app gets a D-Bus of its own, on which this script stands in for the notification service and the tray, and a GNOME
Shell without a screen. It has no sound server and no models, so `--talk` ends with a message and opens no microphone.

Needs `npm run build` in app/ui, then `cargo build -p daybook-app --features shots`, and PyGObject.

usage: desktop.py OUT_DIR
"""
import datetime
import json
import os
import shutil
import signal
import sqlite3
import subprocess
import sys
import threading
import time
from pathlib import Path

from gi.repository import Gio, GLib

from shots import REPO, step, unmount

APP = REPO / "target/debug/daybook"
NOTIFY = """<node><interface name="org.freedesktop.Notifications">
<method name="Notify"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
<arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method>
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
<method name="CloseNotification"><arg type="u" direction="in"/></method>
<signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
<signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
</interface></node>"""
WATCH = """<node><interface name="org.kde.StatusNotifierWatcher">
<method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
<method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
<property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
<property name="ProtocolVersion" type="i" access="read"/>
<property name="RegisteredStatusNotifierItems" type="as" access="read"/>
</interface></node>"""
failed = []


def check(what, ok, detail=""):
    print(f"{'ok  ' if ok else 'FAIL'} {what} {detail}", flush=True)
    if not ok:
        failed.append(what)


def until(what, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        if what():
            return True
        time.sleep(0.1)
    return False


def connect(address):
    flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
    return Gio.DBusConnection.new_for_address_sync(address, flags, None, None)


def call(bus, name, path, interface, method, args=None):
    return bus.call_sync(name, path, interface, method, args, None, Gio.DBusCallFlags.NONE, 5000, None).unpack()


class Desk:
    """Two buses, one for the shell and one for the app, and what the app says on its own."""

    def __init__(self, root, tray):
        self.root, self.told, self.items, self.lines, self.processes = root, [], [], [], []
        for d in ("home", "run", "shots"):
            (root / d).mkdir(parents=True)
        (root / "run").chmod(0o700)
        self.env = {k: v for k, v in os.environ.items() if k in ("LANG", "USER", "LOGNAME", "TZ")} | {
            "HOME": str(root / "home"), "PATH": "/usr/bin:/bin", "XDG_RUNTIME_DIR": str(root / "run"), "DAYBOOK_DATA_DIR": str(root / "data"),
            "DAYBOOK_SHOTS": str(root / "shots"), "GSETTINGS_BACKEND": "memory", "PULSE_SERVER": "none", "PIPEWIRE_REMOTE": "none",
            "LIBGL_ALWAYS_SOFTWARE": "1", "NO_AT_BRIDGE": "1", "WAYLAND_DISPLAY": "daybook-desktop", "GDK_BACKEND": "wayland"}
        for n in ("shell", "app", "system"):
            self.start(["dbus-daemon", "--session", "--nofork", "--nopidfile", f"--address=unix:path={root}/{n}-bus"])
        assert until(lambda: all((root / f"{n}-bus").exists() for n in ("shell", "app", "system")))
        self.env["DBUS_SYSTEM_BUS_ADDRESS"] = f"unix:path={root}/system-bus"
        self.start(["gnome-shell", "--headless", "--no-x11", "--virtual-monitor", "1400x900", "--wayland-display", "daybook-desktop"],
                   DBUS_SESSION_BUS_ADDRESS=f"unix:path={root}/shell-bus")
        assert until(lambda: (root / "run/daybook-desktop").exists(), 40), "no shell"
        self.env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={root}/app-bus"
        self.bus = connect(self.env["DBUS_SESSION_BUS_ADDRESS"])
        self.shell = connect(f"unix:path={root}/shell-bus")
        self.own("org.freedesktop.Notifications", "/org/freedesktop/Notifications", NOTIFY)
        if tray:
            self.own("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher", WATCH)

    def start(self, command, **more):
        p = subprocess.Popen(command, env=self.env | more, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        self.processes.append(p)
        return p

    def own(self, name, path, xml):
        def on_call(_c, sender, _p, _i, method, args, answer):
            args = args.unpack()
            if method == "Notify":
                self.told.append({"title": args[3], "body": args[4], "actions": args[5]})
                return answer.return_value(GLib.Variant("(u)", (len(self.told),)))
            if method == "GetCapabilities":
                return answer.return_value(GLib.Variant("(as)", (["actions", "body", "body-markup"],)))
            if method == "GetServerInformation":
                return answer.return_value(GLib.Variant("(ssss)", ("stand-in", "test", "1", "1.2")))
            if method == "RegisterStatusNotifierItem":
                self.items.append((sender, args[0]))
            answer.return_value(None)

        def on_get(_c, _s, _p, _i, prop):
            return {"IsStatusNotifierHostRegistered": GLib.Variant("b", True), "ProtocolVersion": GLib.Variant("i", 0),
                    "RegisteredStatusNotifierItems": GLib.Variant("as", [])}[prop]

        self.bus.register_object(path, Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], on_call, on_get, None)
        call(self.bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName", GLib.Variant("(su)", (name, 0)))

    def app(self, *args):
        p = subprocess.Popen([APP, *args], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, start_new_session=True)
        self.processes.append(p)
        threading.Thread(target=lambda: self.lines.extend(p.stderr), daemon=True).start()
        return p

    def says(self, words):
        return sum(1 for line in list(self.lines) if words in line)

    def press(self, number, action):
        self.bus.emit_signal(None, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "ActionInvoked", GLib.Variant("(us)", (number, action)))

    def close_window(self):
        """Alt F4, through the remote control of the shell without a screen. Escape first, as it begins with the overview."""
        name = "org.gnome.Mutter.RemoteDesktop"
        path = call(self.shell, name, "/org/gnome/Mutter/RemoteDesktop", name, "CreateSession")[0]
        call(self.shell, name, path, name + ".Session", "Start")
        time.sleep(0.5)
        for key, down in ((1, True), (1, False), (1, True), (1, False), (None, None), (56, True), (62, True), (62, False), (56, False)):
            if key is None:
                time.sleep(1.5)
                continue
            call(self.shell, name, path, name + ".Session", "NotifyKeyboardKeycode", GLib.Variant("(ub)", (key, down)))
            time.sleep(0.1)
        call(self.shell, name, path, name + ".Session", "Stop")

    def rows(self):
        with sqlite3.connect(f"file:{self.root}/data/daybook.db?mode=ro", uri=True) as db:
            return {i: json.loads(r) for i, r in db.execute("SELECT id, row FROM items")}

    def end(self):
        for p in reversed(self.processes):
            for how in (signal.SIGTERM, signal.SIGKILL):
                try:
                    os.killpg(p.pid, how)
                    p.wait(5)
                except (ProcessLookupError, subprocess.TimeoutExpired):
                    pass
        unmount(self.root)


def overdue(root):
    """Three reminders that should have rung an hour ago; one looks like markup."""
    then = datetime.datetime.now() - datetime.timedelta(hours=1)
    with sqlite3.connect(root / "data/daybook.db") as db:
        row = json.loads(db.execute("SELECT row FROM items WHERE kind = 'reminder' AND date IS NOT NULL").fetchone()[0])
        db.execute("DELETE FROM items WHERE kind = 'reminder'")
        ids = []
        for text in ("Pay <b>rent</b> & water", "Call the plumber", "Post the letter"):
            id_ = db.execute("SELECT max(id) + 1 FROM items").fetchone()[0]
            new = row | {"id": id_, "text": text, "date": then.strftime("%Y-%m-%d"), "time": then.strftime("%H:%M"), "fired": None, "done": None}
            db.execute("INSERT INTO items (id, utterance, kind, created, date, deleted, row) VALUES (?, ?, 'reminder', ?, ?, 0, ?)",
                       (id_, new["utterance"], new["created"], new["date"], json.dumps(new)))
            ids.append(id_)
    return ids


def rig(root, tray):
    desk = Desk(root, tray)
    subprocess.run([APP, "--demo", root / "data"], check=True, env=desk.env)
    (root / "shots/steps.json").write_text(json.dumps([step("", "", 100_000)]))
    return desk


def without_a_tray(root):
    desk = rig(root, False)
    try:
        paid, call_, post = overdue(root)
        app = desk.app()
        check("overdue reminders are told", until(lambda: len(desk.told) >= 3), f"{len(desk.told)}")
        told = {t["body"]: n for n, t in enumerate(desk.told, 1)}
        check("they say that they are late, with buttons", all("late" in t["title"] and t["actions"][2:] == ["done", "Done", "later", "In 10 minutes"] for t in desk.told))
        rent = "Pay &lt;b&gt;rent&lt;/b&gt; &amp; water"
        check("words that look like markup are told as words", rent in told, str(list(told)))
        time.sleep(6)
        check("they ring only once", len(desk.told) == 3)
        desk.press(told.get(rent, 1), "done")
        desk.press(told.get("Call the plumber", 2), "later")
        check("Done ticks it off", until(lambda: desk.rows()[paid]["done"]))
        soon = (datetime.datetime.now() + datetime.timedelta(minutes=10)).strftime("%H:%M")
        check("In 10 minutes puts it off", until(lambda: desk.rows()[call_]["fired"] is None) and desk.rows()[call_]["time"][:5] <= soon, desk.rows()[call_]["time"])
        check("the third is as it was", not desk.rows()[post]["done"])
        second = desk.app("--talk")
        check("`--talk` reaches the running app", until(lambda: desk.says("speech model is not installed")) and until(lambda: second.poll() is not None))
        desk.close_window()
        check("without a tray, closing the window ends the app", until(lambda: app.poll() is not None))
    finally:
        desk.end()


def with_a_tray(root):
    desk = rig(root, True)
    try:
        app = desk.app("--talk")
        check("`--talk` also begins when it starts the app", until(lambda: desk.says("speech model is not installed")))
        check("the tray gets an icon", until(lambda: desk.items))
        time.sleep(3)
        desk.close_window()
        check("with a tray, closing the window leaves the app running", not until(lambda: app.poll() is not None, 4))
        sender, path = desk.items[-1]
        path = path if path.startswith("/") else "/StatusNotifierItem"
        menu = call(desk.bus, sender, path, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", ("org.kde.StatusNotifierItem", "Menu")))[0]
        entries = call(desk.bus, sender, menu, "com.canonical.dbusmenu", "GetLayout", GLib.Variant("(iias)", (0, -1, [])))[1][2]
        names = {e[1].get("label", "").replace("_", ""): e[0] for e in entries}
        check("its menu has three entries", list(names) == ["Open Daybook", "Start or stop speaking", "Quit (reminders stop)"], str(list(names)))
        click = lambda n: call(desk.bus, sender, menu, "com.canonical.dbusmenu", "Event", GLib.Variant("(isvu)", (names[n], "clicked", GLib.Variant("s", ""), 0)))
        click("Open Daybook")
        time.sleep(1.5)
        check("Open keeps it running", app.poll() is None)
        click("Quit (reminders stop)")
        check("Quit ends it", until(lambda: app.poll() is not None))
    finally:
        desk.end()


def main():
    root = Path(sys.argv[1]).resolve() / "rig-desktop"
    shutil.rmtree(root, ignore_errors=True)
    loop = GLib.MainLoop()
    threading.Thread(target=loop.run, daemon=True).start()
    without_a_tray(root / "a")
    with_a_tray(root / "b")
    shutil.rmtree(root, ignore_errors=True)
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
