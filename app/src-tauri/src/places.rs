//! Where things are.

use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// `DAYBOOK_DATA_DIR`, or the usual place of the system.
pub fn data() -> Result<PathBuf, String> {
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(dir) = set("DAYBOOK_DATA_DIR") {
        return Ok(dir);
    }
    if home().as_os_str().is_empty() {
        return Err("HOME is not set".into());
    }
    Ok(if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Daybook")
    } else {
        set("XDG_DATA_HOME")
            .unwrap_or_else(|| home().join(".local/share"))
            .join("daybook")
    })
}

pub fn models() -> PathBuf {
    data().unwrap_or_default().join("models")
}

/// A model file of ours, or the one that Earwitness already has.
pub fn model(name: &str) -> PathBuf {
    let ours = models().join(name);
    match ew_types::paths::data_dir() {
        Ok(other) if !ours.exists() && other.join("models").join(name).exists() => other.join("models").join(name),
        _ => ours,
    }
}

pub fn speech_model() -> PathBuf {
    model("tara-q5_0.bin")
}

pub fn voice_is_here() -> bool {
    models().join("kokoro-multi-lang-v1_0/tokens.txt").exists()
}

pub fn opencode() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map_or_else(|| home().join(".config"), PathBuf::from)
        .join("opencode")
}

/// The program next to this one that speaks and finds speech.
pub fn voice_program() -> PathBuf {
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name("daybook-voice")
}
