//! The model of the voice. It is fetched on request. Only named files are taken out of an archive whose SHA-256 is right.

use ew_models::{Checked, From, Model};
use std::fs;
use std::path::{Path, PathBuf};

/// Not the int8 version: it is smaller, but took 3.4 times as long on a laptop processor with 8 cores.
const NAME: &str = "kokoro-multi-lang-v1_0";
const FILES: [&str; 5] = ["model.onnx", "voices.bin", "tokens.txt", "lexicon-us-en.txt", "LICENSE"];

pub fn voice_dir(models: &Path) -> PathBuf {
    models.join(NAME)
}

fn archive() -> Model {
    Model {
        name: "voice".into(),
        purpose: "speaks English and Hindi (Kokoro 82M v1.0)".into(),
        page: "https://huggingface.co/hexgrad/Kokoro-82M".into(),
        licence: "Apache-2.0".into(),
        result: None,
        file: vec![Checked {
            name: format!("{NAME}.tar.bz2"),
            bytes: 349_894_751,
            // The same in the release's own checksum.txt and in GitHub's digest, checked 2027-01-01.
            sha256: "554078e536e7f426be00f3bda601307dbc26b3baa3607af962abe61fe167c25c".into(),
            url: Some(format!(
                "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/{NAME}.tar.bz2"
            )),
        }],
    }
}

type Failure = Box<dyn std::error::Error>;

/// The voice, and Silero VAD from the list of Earwitness.
pub fn pull(models: &Path) -> Result<(), Failure> {
    let mut say = |s: &str| println!("{s}");
    ew_models::find("vad")?.pull(models, &From::Internet, &mut say)?;
    if voice_dir(models).join("tokens.txt").exists() {
        println!("the voice is already there");
        return Ok(());
    }
    let model = archive();
    println!(
        "{}: {}, {} ({} MB)",
        model.name,
        model.purpose,
        model.licence,
        model.download_bytes() >> 20
    );
    model.pull(models, &From::Internet, &mut say)?;
    let file = models.join(format!("{NAME}.tar.bz2"));
    unpack(&file, models)?;
    fs::remove_file(file)?;
    println!("the voice is ready");
    Ok(())
}

/// The speech model of Earwitness, for those who do not have that app.
pub fn pull_speech(models: &Path) -> Result<(), Failure> {
    Ok(ew_models::find("tara")?.pull(models, &From::Internet, &mut |s| println!("{s}"))?)
}

fn unpack(file: &Path, models: &Path) -> Result<(), Failure> {
    let part = models.join(format!("{NAME}.part"));
    let _ = fs::remove_dir_all(&part);
    fs::create_dir_all(&part)?;
    let mut left: Vec<&str> = FILES.to_vec();
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(fs::File::open(file)?));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Some(at) = left.iter().position(|f| path == Path::new(NAME).join(f)) else {
            continue;
        };
        if !entry.header().entry_type().is_file() {
            return Err("the archive holds something else than files".into());
        }
        std::io::copy(&mut entry, &mut fs::File::create(part.join(left.remove(at)))?)?;
    }
    if !left.is_empty() {
        return Err(format!("missing in the archive: {}", left.join(", ")).into());
    }
    fs::rename(&part, voice_dir(models))?;
    Ok(())
}
