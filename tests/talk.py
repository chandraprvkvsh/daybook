#!/usr/bin/env python3
"""The whole voice loop of the real app: a conversation with an interruption, then push-to-talk.

Everything runs on a private sound server and a GNOME Shell without a screen, so nothing is heard or seen, and the real
microphone is not touched. The two sentences are spoken by the app's own voice into a virtual microphone.

Needs `npm run build` in app/ui, then `cargo build -p daybook-app -p daybook-voice --features daybook-app/shots`
(and daybook-app/vulkan for a graphics card), the models, and a language model in LOCAL_LLM_BASE_URL and so on.

usage: talk.py OUT_DIR [hinglish]

"You speak" is set to English, because the voice is American and speaks English. With `hinglish`, the default of the app,
the recogniser often takes the interrupting question for Hindi, and that check then fails.
"""

import json
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

import sound
from shots import HELP, REPO, SIZE, goto, step

FIRST = "Remind me tomorrow at nine to call the dentist, and I need to send the pricing draft to the accountant."
SECOND = "Wait, stop. What did I say about the dentist?"
THIRD = "The demo went well today and I am very happy about it."
TARGET = REPO / "target/debug"


def main():
    out = Path(sys.argv[1]).resolve()
    language = sys.argv[2] if len(sys.argv) > 2 else "english"
    choose = "(() => { const e = [...document.querySelectorAll('select')].find((e) => [...e.options].some((o) => o.value === 'hinglish'));" \
        f"e.value = '{language}'; e.dispatchEvent(new Event('change', {{ bubbles: true }})); }})()"
    root = out / "rig-talk"
    shutil.rmtree(root, ignore_errors=True)
    (root / "shots").mkdir(parents=True)
    (root / "home").mkdir()
    data = root / "data"
    data.mkdir(mode=0o700)
    share = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    (data / "models").symlink_to(share / "daybook/models")
    for name, words in (("first", FIRST), ("second", SECOND), ("third", THIRD)):  # clean, all three are recognised
        subprocess.run([TARGET / "daybook-voice", "wav", data / "models", "af_heart", out / f"{name}.wav"], input=words.encode(),
                       check=True, stdout=subprocess.DEVNULL)
    mic = "document.querySelector('.mic').dispatchEvent(new PointerEvent('%s', { bubbles: true, button: 0 }))"
    (root / "shots/steps.json").write_text(json.dumps([
        step("", HELP + goto("/settings"), 900, size=SIZE),
        step("", choose, 500),
        step("", goto("/"), 500),
        step("", "press('Conversation')", 45_000),
        step("talk-conversation", "press('End')", 1500),
        step("", mic % "pointerdown", 7000),
        step("talk-press", mic % "pointerup", 15_000),
        step("talk-end", "", 500),
    ]))
    failed = []

    def check(what, ok, detail=""):
        print(f"{'ok  ' if ok else 'FAIL'} {what} {detail}")
        if not ok:
            failed.append(what)

    with sound.Server() as s:
        # The loudspeakers are heard in the room, fainter.
        s.pactl("load-module", "module-loopback", "source=speakers.monitor", "sink=room", "latency_msec=40")
        time.sleep(0.5)
        index = json.loads(s.pactl("-f", "json", "list", "sink-inputs"))[0]["index"]
        s.pactl("set-sink-input-volume", str(index), "-10dB")
        ear = subprocess.Popen(["parec", "-d", "speakers.monitor", "--rate=16000", "--channels=1", "--format=s16le", "--raw", str(root / "said.pcm")], env=s.env)
        env = s.env | {k: v for k, v in os.environ.items() if k.startswith("LOCAL_LLM_") or k == "TZ"} | {
            "HOME": str(root / "home"), "PATH": "/usr/bin:/bin", "DAYBOOK_DATA_DIR": str(data), "DAYBOOK_SHOTS": str(root / "shots"),
            "EARWITNESS_DATA_DIR": str(share / "earwitness"), "GSETTINGS_BACKEND": "memory", "LIBGL_ALWAYS_SOFTWARE": "1", "NO_AT_BRIDGE": "1",
            "DBUS_SYSTEM_BUS_ADDRESS": f"unix:path={root}/no-system-bus"}
        shell = "dbus-daemon --session --nofork --nopidfile --address=\"$DBUS_SYSTEM_BUS_ADDRESS\" & bus=$!; sleep 0.5; " \
            "gnome-shell --headless --no-x11 --virtual-monitor 1400x900 --wayland-display daybook-shots >\"$HOME/shell.log\" 2>&1 & pid=$!; " \
            "i=0; while [ ! -S \"$XDG_RUNTIME_DIR/daybook-shots\" ] && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done; " \
            f"WAYLAND_DISPLAY=daybook-shots GDK_BACKEND=wayland '{TARGET / 'daybook'}'; kill $pid $bus"
        p = subprocess.Popen(["dbus-run-session", "--", "sh", "-c", shell], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True)
        def give_up():
            failed.append("finishes within 150 s")
            print("FAIL it did not finish within 150 s", flush=True)
            os.killpg(p.pid, signal.SIGKILL)  # ending only dbus-run-session leaves the app holding the pipe

        watchdog = threading.Timer(150, give_up)
        watchdog.start()
        begin, last, spoken, seen = time.time(), None, 0, []
        for line in p.stdout:
            if not line.startswith("talk: "):
                if "panicked" in line or line.startswith(("page: ", "warning:")):
                    print(line.strip())
                continue
            t = json.loads(line[6:])
            now = (t["phase"], t["handsFree"], t["heard"], t["saying"], t["error"], t["note"])
            if now == last:
                continue
            last = now
            seen.append(t)
            print(f"{time.time() - begin:6.1f} {t['phase']:9} heard={t['heard']!r} saying={t['saying']!r} {t['error'] or t['note'] or ''}")
            if spoken == 0 and t["handsFree"] and t["phase"] == "listening":
                spoken = 1
                time.sleep(1)
                s.speak(out / "first.wav")
            elif spoken == 1 and t["phase"] == "speaking":
                spoken = 2
                threading.Timer(2.2, lambda: s.speak(out / "second.wav")).start()
            elif spoken == 2 and not t["handsFree"] and t["phase"] == "hearing":
                spoken = 3
                threading.Timer(0.6, lambda: s.speak(out / "third.wav")).start()
        p.wait()
        watchdog.cancel()
        ear.terminate(), ear.wait()
        try:
            os.killpg(p.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        sound.save(out / "said.wav", sound.samples(root / "said.pcm"))
    phases = [t["phase"] for t in seen if t["handsFree"]]
    heard = " | ".join(dict.fromkeys(t["heard"] for t in seen if t["heard"]))
    replies = list(dict.fromkeys(t["saying"] for t in seen if t["saying"]))
    check("the first sentence is heard", "dentist" in heard and "pricing draft" in heard)
    check("the reply says what was filed", bool(replies) and "dentist" in replies[0])
    check("the user interrupts the reply", "hearing" in phases[phases.index("speaking") + 1:][:1] if "speaking" in phases else False)
    check("the question is answered from the user's own items", len(replies) > 1 and "dentist" in replies[1] and "9" in replies[1] + replies[1].replace("nine", "9"))
    check("it listens again afterwards and does not hear itself", phases[-1:] == ["listening"] and len(replies) == 2, f"{len(replies)} replies")
    check("push-to-talk files without speaking", "happy" in heard and seen[-1]["phase"] == "idle" and not seen[-1]["saying"])
    check("no error is shown", not [t["error"] for t in seen if t["error"]])
    for picture in (root / "shots").glob("*.png"):
        shutil.copy(picture, out / picture.name)
    shutil.rmtree(root, ignore_errors=True)
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
