#!/usr/bin/env python3
"""Pictures of every screen of the real app with made-up data.

Needs `npm run build` in app/ui, then `cargo build -p daybook-app --features shots`.

usage: shots.py OUT_DIR

The app runs with its own home, data, runtime directory and D-Bus, on a GNOME Shell without a screen. It cannot reach
the real desktop, its notifications or its sound. Its language model is a stand-in in this script.
"""

import http.server
import json
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
SIZE = [1180, 820]
IDLE = {"phase": "idle", "handsFree": False, "level": 0, "seconds": 0, "heard": None, "saying": None, "note": None, "error": None}
HELP = """
window.press = (text) => {
  const all = [...document.querySelectorAll('button, a')];
  const el = all.find((e) => e.textContent.trim() === text) || all.find((e) => e.textContent.includes(text));
  if (el) el.click(); else document.title = 'NOT FOUND ' + text;
};
window.type = (sel, text) => {
  const el = document.querySelector(sel);
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, text);
  el.focus(); el.dispatchEvent(new Event('input', { bubbles: true }));
};
window.key = (key, more) => (document.activeElement || document.body).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more }));
"""
# Finds text that does not stand out enough from what is behind it, and controls without a name.
AUDIT = """
(() => {
  const num = (c) => { const m = c.match(/[\\d.]+/g).map(Number); return m.length < 4 ? [...m, 1] : m; };
  const lum = (c) => c.slice(0, 3).map((v) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4).reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i], 0);
  const back = (e) => { for (; e; e = e.parentElement) { const c = num(getComputedStyle(e).backgroundColor); if (c[3] > 0.99) return c; } return [255, 255, 255, 1]; };
  const bad = [];
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const e = walk.currentNode.parentElement;
    if (!walk.currentNode.data.trim() || !e.checkVisibility() || e.closest('.hidden, .skip, :disabled, script')) continue;
    const [a, b] = [lum(num(getComputedStyle(e).color)), lum(back(e))];
    const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    if (ratio < 4.5) bad.push(ratio.toFixed(2) + ' ' + walk.currentNode.data.trim().slice(0, 25));
  }
  for (const e of document.querySelectorAll('button, a, input, select, textarea'))
    if (e.checkVisibility() && !(e.textContent.trim() || e.getAttribute('aria-label') || e.labels?.length)) bad.push('no name: ' + e.outerHTML.slice(0, 60));
  const main = document.querySelector('main');
  if (main.scrollWidth > main.clientWidth) bad.push('too wide');
  const detail = document.querySelector('.detail');
  if (detail && detail.clientHeight < innerHeight / 2) bad.push('details cut to ' + detail.clientHeight + ' px');
  document.title = 'AUDIT ' + document.documentElement.dataset.theme + ' ' + location.hash + ' ' + (bad.length ? 'BAD ' + JSON.stringify([...new Set(bad)]) : 'ok');
})();
"""


def step(name="", run="", wait=500, size=None, event=None):
    return {"name": name, "run": run, "wait_ms": wait, "size": size, "event": event}


def goto(path):
    return f"location.hash = '#{path}'; document.querySelector('main').scrollTop = 0;"


def screen(name, path, more=()):
    return [step(name, goto(path), 900), step("", AUDIT, 200), *more]


def talk(**what):
    return ["talk", IDLE | what]


def steps():
    out = []
    for theme in ("light", "dark"):
        out.append(step("", f"{HELP} document.documentElement.dataset.theme = '{theme}'; {goto('/')}", size=SIZE))
        part = [
            *screen("today", "/", [step("today-end", "document.querySelector('main').scrollTop = 1e6"), step("", "document.querySelector('main').scrollTop = 0")]),
            step("details", "document.querySelector('[aria-label=\"Due today\"] [data-row]').click()", 1200),
            step("", AUDIT, 200),
            step("", "document.querySelector('[aria-label=\"Close details\"]')?.click()"),
            step("listening", "", 500, None, talk(phase="hearing", level=0.7, seconds=6)),
            step("conversation", "", 500, None, talk(phase="speaking", handsFree=True, saying="Two things. Task: send the pricing draft to Asha, today at 5. And I'll remind you tomorrow at 9 to call the dentist.")),
            step("", AUDIT, 200),
            step("failed", "", 500, None, talk(error="The speech model is not installed. Get it in Settings, or type.")),
            step("", "", 300, None, talk()),
            *screen("all", "/all", [step("search", "type('#search', 'workshop')", 900), step("", "type('#search', '')")]),
            *screen("journal", "/journal"),
            *screen("reminders", "/reminders"),
            *screen("actions", "/actions"),
            *screen("settings", "/settings", [step("settings-end", "document.querySelector('main').scrollTop = 1e6")]),
            step("keys", "document.activeElement.blur(); key('?')", 1500),
            step("", AUDIT + "press('Close')", 200),
            step("palette", "key('k', { ctrlKey: true }); setTimeout(() => type('.palette-text', 'draft'), 100)", 900),
            step("", "document.querySelector('dialog').close()"),
        ]
        out += [{**s, "name": s["name"] and f"{s['name']}-{theme}"} for s in part]
    return out + [
        step("", f"document.documentElement.dataset.theme = 'light'; {goto('/')}"),
        # The whole way: typed, sorted by the stand-in, filed, moved by one key, taken back.
        step("", "type('#capture', 'kal gyarah baje Meera ko report bhejni hai')", 300),
        step("typed", "key('Enter')", 2500),
        step("", "key('4')", 900),
        step("moved", "document.title = 'MOVED ' + document.querySelector('.filed .badge').textContent"),
        step("", "document.activeElement.blur(); key('z', { ctrlKey: true })", 900),
        step("undone", "document.title = 'UNDONE ' + document.querySelector('.toast').textContent"),
        step("narrow", goto("/"), 900, [600, 760]),
        step("", AUDIT, 200),
        step("narrow-details", "document.querySelector('[data-row]').click()", 9000),
        step("", AUDIT, 200),
    ]


class Model(http.server.BaseHTTPRequestHandler):
    """Answers like an OpenAI-compatible server: always one task for tomorrow at eleven."""

    def do_POST(self):
        self.rfile.read(int(self.headers["content-length"]))
        tomorrow = time.strftime("%Y-%m-%d", time.localtime(time.time() + 86_400))
        item = {"kind": "task", "text": "Send the report to Meera", "quote": "kal gyarah baje Meera ko report bhejni hai", "date": tomorrow,
                "time": "11:00", "draft": None, "task": None, "sure": True}
        body = json.dumps({"choices": [{"message": {"role": "assistant", "content": json.dumps({"items": [item]})}, "finish_reason": "stop"}]}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def unmount(root):
    """Services that D-Bus started for the shell can leave these behind, and then the folder cannot be deleted."""
    for line in Path("/proc/mounts").read_text().splitlines():
        if line.split()[1].startswith(f"{root}/"):
            subprocess.run(["fusermount3", "-u", line.split()[1]], check=False)


def main():
    out = Path(sys.argv[1]).resolve()
    root = out / "rig"
    unmount(root)
    shutil.rmtree(root, ignore_errors=True)
    home, data, run, shots = (root / n for n in ("home", "data", "run", "shots"))
    for d in (home, run, shots):
        d.mkdir(parents=True)
    run.chmod(0o700)
    # A time zone in which it is afternoon, whenever this runs.
    os.environ["TZ"] = "Etc/GMT%+d" % -((15 - time.gmtime().tm_hour + 11) % 24 - 11)
    time.tzset()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    keep = {k: v for k, v in os.environ.items() if k in ("LANG", "LC_ALL", "USER", "LOGNAME", "TZ")}
    env = keep | {
        "HOME": str(home), "PATH": "/usr/bin:/bin", "XDG_RUNTIME_DIR": str(run), "DAYBOOK_DATA_DIR": str(data), "DAYBOOK_SHOTS": str(shots),
        "LOCAL_LLM_BASE_URL": f"http://127.0.0.1:{server.server_port}/v1", "LOCAL_LLM_MODEL": "stand-in",
        "GSETTINGS_BACKEND": "memory", "PULSE_SERVER": "none", "PIPEWIRE_REMOTE": "none", "LIBGL_ALWAYS_SOFTWARE": "1", "NO_AT_BRIDGE": "1",
        "DBUS_SYSTEM_BUS_ADDRESS": f"unix:path={root}/no-system-bus",
    }
    app = REPO / "target/debug/daybook"
    subprocess.run([app, "--demo", data], check=True, env=env)
    (shots / "steps.json").write_text(json.dumps(steps()))
    shell = "dbus-daemon --session --nofork --nopidfile --address=\"$DBUS_SYSTEM_BUS_ADDRESS\" & bus=$!; sleep 0.5; " \
        "gnome-shell --headless --no-x11 --virtual-monitor 1400x900 --wayland-display daybook-shots >\"$HOME/shell.log\" 2>&1 & pid=$!; " \
        "i=0; while [ ! -S \"$XDG_RUNTIME_DIR/daybook-shots\" ] && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done; " \
        f"WAYLAND_DISPLAY=daybook-shots GDK_BACKEND=wayland '{app}'; kill $pid $bus"
    with open(root / "log", "w") as log:
        p = subprocess.Popen(["dbus-run-session", "--", "sh", "-c", shell], env=env, stdout=log, stderr=log, start_new_session=True)
        try:
            p.wait(300)
        finally:
            try:
                os.killpg(p.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
    for picture in shots.glob("*.png"):
        shutil.copy(picture, out / picture.name)
    lines = (root / "log").read_text().splitlines()
    print("\n".join(line for line in lines if line.startswith(("page: ", "warning:")) or "panicked" in line))
    wanted = sum(1 for s in steps() if s["name"])
    print(f"{len(list(shots.glob('*.png')))} of {wanted} pictures")
    unmount(root)
    if not os.environ.get("KEEP"):
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main()
