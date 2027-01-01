//! For tests/sound.py, on a sound server of its own. Records what the microphone hears into a file while a file is
//! played, twice with a pause of 3 s: loop SECONDS HEARD.pcm [PLAY.pcm] (16 kHz and 24 kHz, 16-bit, one channel).

use daybook_sound::{Event, Sound, Use};
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert!(
        std::env::var("PULSE_SERVER").is_ok_and(|s| s.contains("daybook-sound-test")),
        "only on the sound server of the test"
    );
    let heard: Arc<Mutex<Vec<u8>>> = Arc::default();
    let h = heard.clone();
    let sound = Sound::open(
        Use {
            microphone: true,
            loudspeaker: args.len() > 2,
        },
        move |e| match e {
            Event::Sound(s) => h.lock().unwrap().extend(s.iter().flat_map(|s| s.to_le_bytes())),
            other => println!("{other:?}"),
        },
    )
    .expect("sound");
    println!("cancels echo: {}", sound.cancels_echo());
    if let Some(file) = args.get(2) {
        let bytes = std::fs::read(file).unwrap();
        let voice: Vec<i16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let pause = std::time::Duration::from_secs(3);
        std::thread::sleep(pause);
        sound.play(voice.clone());
        std::thread::sleep(pause + std::time::Duration::from_secs_f32(voice.len() as f32 / 24_000.0));
        sound.play(voice);
    }
    std::thread::sleep(std::time::Duration::from_secs_f32(args[0].parse().unwrap()));
    sound.hush();
    drop(sound);
    std::fs::write(&args[1], &*heard.lock().unwrap()).unwrap();
}
