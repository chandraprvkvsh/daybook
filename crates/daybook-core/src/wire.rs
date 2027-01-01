//! How the app talks to `daybook-voice`: a letter, the length as four bytes, and the content, over standard input and output.
//! That program exists because sherpa-onnx and whisper.cpp must not be linked into the same one (see `ew-voice`).

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

const MOST: usize = 16 << 20;

/// To the voice program.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Sound from the microphone, 16 kHz.
    Sound(Vec<i16>),
    /// Forget the sound so far.
    Reset,
    Say(Say),
    /// Stop speaking and drop what was still to be said.
    Hush,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Say {
    pub id: u32,
    pub text: String,
    pub hindi: bool,
    pub voice: String,
    pub speed: f32,
}

/// From the voice program.
#[derive(Debug, Clone, PartialEq)]
pub enum Tell {
    /// Someone begins or stops to speak.
    Speech(bool),
    /// A piece of what is said, at [`SPOKEN_RATE`].
    Piece(u32, Vec<i16>),
    /// That was all of it.
    Said(u32),
    Failed(String),
}

pub const SPOKEN_RATE: usize = 24_000;

fn bytes(sound: &[i16]) -> Vec<u8> {
    sound.iter().flat_map(|s| s.to_le_bytes()).collect()
}

fn sound(bytes: &[u8]) -> Vec<i16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect()
}

fn put(to: &mut impl Write, letter: u8, content: &[u8]) -> io::Result<()> {
    let mut all = vec![letter];
    all.extend((content.len() as u32).to_le_bytes());
    all.extend(content);
    to.write_all(&all)?;
    to.flush()
}

fn odd(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// `None` at the end.
fn get(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0; 5];
    match from.read_exact(&mut head[..1]) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    from.read_exact(&mut head[1..])?;
    let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > MOST {
        return Err(odd("a message is too long"));
    }
    let mut content = vec![0; length];
    from.read_exact(&mut content)?;
    Ok(Some((head[0], content)))
}

impl Ask {
    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Sound(s) => put(to, b'A', &bytes(s)),
            Self::Reset => put(to, b'R', &[]),
            Self::Say(s) => put(to, b'S', &serde_json::to_vec(s)?),
            Self::Hush => put(to, b'X', &[]),
        }
    }

    pub fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((letter, content)) = get(from)? else {
            return Ok(None);
        };
        Ok(Some(match letter {
            b'A' => Self::Sound(sound(&content)),
            b'R' => Self::Reset,
            b'S' => Self::Say(serde_json::from_slice(&content)?),
            b'X' => Self::Hush,
            _ => return Err(odd("an unknown message")),
        }))
    }
}

impl Tell {
    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Speech(on) => put(to, b'V', &[u8::from(*on)]),
            Self::Piece(id, s) => put(to, b'P', &[&id.to_le_bytes()[..], &bytes(s)].concat()),
            Self::Said(id) => put(to, b'E', &id.to_le_bytes()),
            Self::Failed(why) => put(to, b'F', why.as_bytes()),
        }
    }

    pub fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((letter, content)) = get(from)? else {
            return Ok(None);
        };
        let id = || {
            content
                .first_chunk()
                .map(|b| u32::from_le_bytes(*b))
                .ok_or_else(|| odd("a message is too short"))
        };
        Ok(Some(match letter {
            b'V' => Self::Speech(content == [1]),
            b'P' => Self::Piece(id()?, sound(&content[4..])),
            b'E' => Self::Said(id()?),
            b'F' => Self::Failed(String::from_utf8_lossy(&content).into_owned()),
            _ => return Err(odd("an unknown message")),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_arrives_as_it_was_sent() {
        let say = Say {
            id: 7,
            text: "नमस्ते".into(),
            hindi: true,
            voice: "hf_alpha".into(),
            speed: 1.0,
        };
        let asks = [Ask::Sound(vec![1, -2, i16::MIN]), Ask::Reset, Ask::Say(say), Ask::Hush];
        let mut line = Vec::new();
        asks.iter().for_each(|a| a.write(&mut line).unwrap());
        let mut from = &line[..];
        for a in asks {
            assert_eq!(Ask::read(&mut from).unwrap(), Some(a));
        }
        assert_eq!(Ask::read(&mut from).unwrap(), None);
        let tells = [
            Tell::Speech(true),
            Tell::Speech(false),
            Tell::Piece(9, vec![5, 6]),
            Tell::Said(9),
            Tell::Failed("no".into()),
        ];
        let mut line = Vec::new();
        tells.iter().for_each(|t| t.write(&mut line).unwrap());
        let mut from = &line[..];
        for t in tells {
            assert_eq!(Tell::read(&mut from).unwrap(), Some(t));
        }
    }

    #[test]
    fn broken_messages_are_errors() {
        for bad in [
            &b"Z\0\0\0\0"[..],
            b"P\x01\0\0\0x",
            b"A\xff\xff\xff\xff",
            b"A\x04\0\0\0x",
            b"V\x01",
        ] {
            assert!(Tell::read(&mut &bad[..]).is_err(), "{bad:?}");
        }
    }
}
