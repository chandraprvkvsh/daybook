//! Text of WAV files, to check the spoken voice and the speech model without any sound device.
//!
//! hear MODEL.bin LANGUAGE FILE.wav...    (16-bit, one channel, 16 kHz)

use daybook_core::voice::{Heard, Report, Voice};
use daybook_speech::LocalVoice;
use std::sync::{Arc, Mutex, mpsc::channel};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [model, language, files @ ..] = &args[..] else {
        panic!("usage: hear MODEL.bin LANGUAGE FILE.wav...")
    };
    let language = language.clone();
    let clips = std::env::temp_dir().join(format!("daybook-hear-{}", std::process::id()));
    let voice = LocalVoice::new(model.into(), clips.clone(), Arc::new(move || language.clone()));
    for file in files {
        let bytes = std::fs::read(file).expect("the file");
        let sound: Vec<i16> = bytes[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let report: Report = Arc::new(move |h| tx.lock().unwrap().send(h).unwrap());
        let mut turn = voice.listen(report).expect("a turn");
        turn.hear(&sound);
        let begin = std::time::Instant::now();
        turn.finish();
        match rx.recv().expect("an answer") {
            Heard::Words { text, unsure } => println!(
                "{file}: {text}{} [{:.1} s]",
                if unsure { " (unsure)" } else { "" },
                begin.elapsed().as_secs_f32()
            ),
            other => println!("{file}: {other:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(clips);
}
