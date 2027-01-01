#!/usr/bin/env python3
"""Capture, playback and echo cancelling on a sound server of its own. Nothing is heard and no real device is touched.

Needs PipeWire, WirePlumber, pactl and GStreamer, and: cargo build -p daybook-sound --example loop

usage: tests/sound.py USER_16k.wav VOICE_24k.wav [--keep DIR]
"""
import array
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
import wave
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
LOOP = Path(__file__).resolve().parents[1] / "target/debug/examples/loop"


class Server:
    """PipeWire without any hardware, in a directory of its own. The names of the desktop's servers are taken out of
    the environment, and there is no session bus."""

    def __enter__(self):
        self.dir = Path(tempfile.mkdtemp(prefix="daybook-sound-test-"))
        self.env = {k: v for k, v in os.environ.items() if k in ("PATH", "LANG", "HOME")}
        self.env |= {"XDG_RUNTIME_DIR": str(self.dir), "XDG_STATE_HOME": str(self.dir / "s"), "XDG_CONFIG_HOME": str(self.dir / "c"),
                     "DBUS_SESSION_BUS_ADDRESS": "unix:path=/nonexistent", "LC_ALL": "C.UTF-8"}
        self.processes = []
        with open(self.dir / "log", "w") as log:
            for command in (["pipewire"], ["wireplumber", "-p", "policy"], ["pipewire-pulse"]):
                self.processes.append(subprocess.Popen(command, env=self.env, stdout=log, stderr=log))
                time.sleep(1)
        self.env |= {"PULSE_SERVER": f"unix:{self.dir}/pulse/native", "PIPEWIRE_RUNTIME_DIR": str(self.dir)}
        try:
            names = [s["name"] for kind in ("sinks", "sources") for s in json.loads(self.pactl("-f", "json", "list", "short", kind))]
            assert not [n for n in names if n.startswith(("alsa", "bluez", "v4l2"))], f"real devices: {names}"
            for sink in ("room", "speakers"):
                self.pactl("load-module", "module-null-sink", f"sink_name={sink}", "rate=48000")
            self.pactl("load-module", "module-remap-source", "master=room.monitor", "source_name=mic")
            time.sleep(0.5)
            self.pactl("set-default-sink", "speakers")
            self.pactl("set-default-source", "mic")
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_):
        for p in reversed(self.processes):
            p.terminate()
            p.wait()
        shutil.rmtree(self.dir, ignore_errors=True)

    def pactl(self, *args):
        r = subprocess.run(["pactl", *args], env=self.env, capture_output=True, text=True, timeout=10)
        assert r.returncode == 0, f"{args}: {r.stderr}"
        return r.stdout

    def speak(self, wav):
        """The user speaks in the room."""
        return subprocess.Popen(["gst-launch-1.0", "-q", "filesrc", f"location={wav}", "!", "wavparse", "!", "audioconvert", "!",
                                 "audioresample", "!", "pulsesink", "device=room"], env=self.env)

    def loop(self, seconds, *play):
        out = self.dir / "heard.pcm"
        p = subprocess.Popen([LOOP, str(seconds), out, *play], env=self.env, stdout=subprocess.PIPE, text=True)
        return p, out


def samples(path):
    a = array.array("h")
    a.frombytes(Path(path).read_bytes())
    return a


def db(a):
    return 20 * math.log10(max(1.0, math.sqrt(sum(x * x for x in a) / max(1, len(a)))) / 32768)


def save(path, a):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1), w.setsampwidth(2), w.setframerate(16000)
        w.writeframes(a.tobytes())


def main():
    user, voice = map(Path, sys.argv[1:3])
    keep = Path(sys.argv[4]) if "--keep" in sys.argv else None
    failed = []

    def check(what, ok, detail):
        print(f"{'ok  ' if ok else 'FAIL'} {what}: {detail}")
        if not ok:
            failed.append(what)

    with Server() as s:
        voice_pcm = s.dir / "voice.pcm"
        with wave.open(str(voice)) as w:
            voice_pcm.write_bytes(w.readframes(w.getnframes()))
            length = w.getnframes() / w.getframerate()

        p, out = s.loop(8)
        time.sleep(1.5)
        s.speak(user).wait()
        p.wait(20)
        plain = samples(out)
        check("the microphone is heard", abs(len(plain) / 16000 - 8) < 0.7 and db(plain) > -45, f"{len(plain) / 16000:.1f} s, {db(plain):.0f} dB")
        if keep:
            save(keep / "heard-user.wav", plain)

        # The loudspeakers are heard in the room, 10 dB fainter and 40 ms later.
        s.pactl("load-module", "module-loopback", "source=speakers.monitor", "sink=room", "latency_msec=40")
        time.sleep(0.5)
        index = json.loads(s.pactl("-f", "json", "list", "sink-inputs"))[0]["index"]
        s.pactl("set-sink-input-volume", str(index), "-10dB")
        room = s.dir / "room.pcm"
        ear = subprocess.Popen(["parec", "-d", "mic", "--rate=16000", "--channels=1", "--format=s16le", "--raw", str(room)], env=s.env)
        # It is played twice, with silence before and between, like the replies of a conversation.
        p, out = s.loop(length + 1.5, voice_pcm)
        said, _ = p.communicate(timeout=2 * length + 30)
        ear.terminate(), ear.wait()
        check("the end of the playback is told", "Quiet" in said, said.split("\n")[1:2])
        if "cancels echo: true" in said:
            cut = lambda a: a[int(16000 * 3.3):int(16000 * (3 + length))]
            again = lambda a: a[int(16000 * (6.3 + length)):int(16000 * (6 + 2 * length))]
            for name, part in (("first", cut), ("second", again)):
                before, after = db(part(samples(room))), db(part(samples(out)))
                check(f"our own voice is taken out of the {name} reply", before - after > 15, f"{before:.0f} dB in the room, {after:.0f} dB after")
            if keep:
                save(keep / "heard-echo.wav", samples(out))
            p, out = s.loop(length + 1.5, voice_pcm)
            time.sleep(4)
            s.speak(user).wait()
            p.wait(60)
            both = samples(out)
            check("the user is heard over it", db(cut(both)) > after + 8, f"{db(cut(both)):.0f} dB")
            if keep:
                save(keep / "heard-both.wav", both)
        else:
            print("skip echo: webrtcdsp is not installed")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
