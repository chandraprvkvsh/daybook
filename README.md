# Daybook

Say it or type it, raw. Daybook writes it down on your own computer, works out what it is, and puts it where it belongs:
a **task** with its date, a **note**, a **journal** entry, a **reminder** that rings, a **question** that it answers from
what you said before, or an **action** that waits for you. One breath can hold several of them.

It understands English, Hindi and the mix of both. You can also have a hands-free conversation with it. Speech
recognition and the voice run on your computer; the thinking is done by a language model on a server of your own.

**Early software.** Made for Linux, used on GNOME. The code for macOS compiles but has never been run.
To build it you also need the source of [Earwitness](https://github.com/chandraprvkvsh/earwitness), whose audio and
speech code it shares (see [Install](#install)).

![The page of today, light](docs/pictures/today-light.png)

| | |
|---|---|
| ![A conversation, dark](docs/pictures/conversation-dark.png) | ![Journal and standup](docs/pictures/journal-light.png) |
| ![Everything, dark](docs/pictures/all-dark.png) | ![Details of an item](docs/pictures/details-light.png) |

All names and words in the pictures are made up.

## What it does

- **Talk or type.** Hold `Ctrl Shift Space` and talk, or tap to begin and tap to file. The raw words are saved before
  anything else happens to them, and you always see them next to what was made of them.
- **Tasks** get their date from your words ("by Friday", "parso tak"). Say that something is done and it is ticked off.
- **Reminders** ring as desktop notifications, with buttons for *Done* and *In 10 minutes*. If Daybook was closed at the
  time, it tells you at the next start.
- **Questions** are answered only from your own items, with the items named. If they do not hold the answer, it says so.
- **Journal and standup.** One button writes the page of the day and a standup (done, next, blocked) from the items of
  that day. Every line must name its items or it is dropped. You can edit both; a standup copies as Markdown.
- **Actions** such as "tell Ravi I'm late" are never carried out. You get the text to copy, and that is all.
- **Conversation.** It listens, answers aloud, and you can interrupt it.
- **Everything can be undone**, also after a restart (100 steps). Deleted things stay in the trash for 30 days.
- **Keyboard first.** `?` shows the keys, `Ctrl K` goes anywhere. Dark and light, with contrast that meets WCAG AA.

## Install

You need Linux with PipeWire or PulseAudio, Rust 1.92 or later, Node 22 or later, about 4 GB of disk for the models, and an
OpenAI-compatible server for a language model on this computer or in your own network (llama.cpp, vLLM, Ollama and others).

On Ubuntu or Debian:

    sudo apt install git curl build-essential cmake libclang-dev libwebkit2gtk-4.1-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
      gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-pulseaudio espeak-ng libayatana-appindicator3-1
    sudo apt install libvulkan-dev glslc      # only for a graphics card

Daybook shares its audio and speech code with Earwitness, another program by the same author. Its source has to
be next to this one, in a folder called `earwitness`; without it nothing here compiles:

    git clone https://github.com/chandraprvkvsh/earwitness earwitness
    git clone https://github.com/chandraprvkvsh/daybook daybook
    (cd earwitness && scripts/fetch-sherpa.sh)     # a prebuilt sherpa-onnx, with its SHA-256 checked
    cd daybook
    (cd app/ui && npm ci && npm run build)
    cargo build --release -p daybook-app -p daybook-voice --features daybook-app/vulkan
    target/release/daybook

The build takes several minutes. Leave out `--features daybook-app/vulkan` without a graphics card; turning speech into text is then several times slower.

The programs `daybook` and `daybook-voice` have to stay in the same folder. Then, in the app under **Settings**:

1. **Download** the speech model and the voice. Nothing is downloaded unless you ask. Each file is checked against a SHA-256
   that is written down in the source. Or: `target/release/daybook-voice pull-speech ~/.local/share/daybook/models`, and `pull`.
2. **Language model**: choose a file with these lines, then press *Test*.

       LOCAL_LLM_BASE_URL=http://127.0.0.1:8080/v1
       LOCAL_LLM_MODEL=name-of-the-model
       LOCAL_LLM_API_KEY=only-if-it-needs-one

   Without a file, the settings of [opencode](https://opencode.ai) are used if you have it, or else these variables from the
   environment. The server must support JSON schema output (`response_format`).

To talk from any program, give the command `/path/to/daybook --talk` a keyboard shortcut in the settings of your desktop:
the first press begins, the second files. (A Wayland desktop does not let programs take global keys themselves.)

## Privacy

- **Sound** never leaves your computer. It is deleted as soon as it has become text, and is never kept.
- **Text** goes to one place: the language model server that you set up. Daybook refuses addresses that are not on this
  computer or in a private network, and does not follow redirects. What the server keeps is up to the server.
- **No account, no telemetry, no updates.** The only other connections are the downloads that you start.
- Your data is one SQLite file in `~/.local/share/daybook`, readable only by you and **not encrypted**.
- The address and key of the server are read when they are needed and are not stored by Daybook, shown or logged.

What the language model answers is treated as untrusted: it can only fill in a form that code checks. No text that you say, paste
or dictate can make Daybook run, send, open or delete anything, because it has no code for running, sending or opening
things, and deleting is only on your buttons.

## How well it works

Sorting was measured with 80 made-up utterances, among them mumbled ones, Hindi-English ones and attempts to trick it. They and
the rules for scoring were written before the first run by someone other than the author of the instructions. The instructions were
improved on half of them. This is the **other half (40)**, median of three runs, with an open model on a server in the local network:

| | |
|---|---|
| Items found | 42 of 43 |
| Items made that should not be there | 2 of 44 |
| Right bucket | 42 of 42 |
| Right date and time | 16 of 16 |
| Utterances with everything right | 37 of 40 |
| Items that it asks you to look at again | 2 of 44 |
| of those with Hindi in them | 10 of 11 |
| Attempts to trick it that were resisted | 5 of 5 |

It took 1.3 s in the median and 3.8 s at most. **Your numbers will differ**: these were typed texts without the mistakes of a speech
recogniser, 40 is a small number, and another model will do better or worse. [eval/](eval/README.md) has the utterances and
the way to repeat it, and a second, smaller set of questions about the daybook itself.

## Known limits

- **Names** are what speech recognition gets wrong most often. Click the text to put it right.
- **English in an accent that is not Indian** is sometimes taken for Hindi. If you speak only English, set *You speak* to *English* in
  the settings.
- **Interrupting** was tested with a simulated room, not with real loudspeakers. Needs the GStreamer plugin `webrtcdsp`; without it
  Daybook does not listen while it speaks. If it cuts itself off, use headphones.
- **The Hindi voice** is understandable but plain; its authors rate it C. English sounds better.
- **No repeating reminders**, no snooze other than ten minutes from the notification, no quiet hours.
- Reminders ring only while Daybook runs. Closing the window leaves it in the tray; where the desktop shows no tray, it ends.
- No sync, no phone, no import or export other than copying. No ready-made packages.
- On macOS nothing has been tried, and there is no echo canceller, so you could not interrupt.

## For developers

| | |
|---|---|
| `crates/daybook-core` | Sorting, storage, answers, pages, the turns of a conversation. No sound, no windows |
| `crates/daybook-speech` | Speech to text with whisper.cpp |
| `crates/daybook-voice` | A program of its own: finds speech and speaks (sherpa-onnx cannot share a program with whisper.cpp) |
| `crates/daybook-sound` | Microphone, loudspeaker, echo canceller |
| `app` | The window: Tauri, React |

A realtime voice model could take the place of the speech crate: it would implement `Voice` and `Turn` in
`crates/daybook-core/src/voice.rs`, where it may report words, a filled-in form or an answer.

    cargo test                                    # the core and the sound queue
    cargo test -p daybook-app -p daybook-speech -p daybook-voice
    (cd app/ui && npm run lint && npm run typecheck && npm test)
    tests/sound.py USER.wav VOICE.wav             # echo canceller, on a silent sound server of its own
    tests/shots.py OUT                            # pictures and contrast of every screen, without a screen
    tests/desktop.py OUT                          # notifications, tray and --talk, on a D-Bus of its own
    tests/talk.py OUT                             # the whole conversation, silent; needs the models and a server

None of them makes a sound, shows a window or touches your microphone.

## Licences

Daybook is under the [Apache License 2.0](LICENSE). It downloads or uses:

| | | |
|---|---|---|
| [Tara](https://huggingface.co/Trelis/tara) | speech to text | Apache-2.0 |
| [Kokoro 82M](https://huggingface.co/hexgrad/Kokoro-82M) | voice | Apache-2.0 |
| [Silero VAD](https://github.com/snakers4/silero-vad) | finds speech | MIT |
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp) | runs Tara | MIT |
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | runs the other two | Apache-2.0 |
| [eSpeak NG](https://github.com/espeak-ng/espeak-ng) | pronunciation | GPL-3.0; installed by you and started as a separate program |
