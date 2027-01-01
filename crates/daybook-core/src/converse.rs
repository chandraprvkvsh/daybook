//! The turns of a hands-free conversation. Only decisions; sound and models are elsewhere.

use crate::voice::Spoken;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Waiting for the user to speak.
    Listening,
    Hearing,
    /// Words are being made out, filed or answered.
    Thinking,
    Speaking,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Someone begins to speak, or has been silent long enough.
    Speech(bool),
    /// There was nothing in the last turn.
    Nothing,
    Reply(Spoken),
    /// The last of the reply was played.
    Played,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    /// Give the sound to the speech model from now on, with the moment before.
    Begin,
    End,
    Say(Spoken),
    Hush,
}

#[derive(Debug)]
pub struct Conversation {
    pub phase: Phase,
}

impl Default for Conversation {
    fn default() -> Self {
        Self {
            phase: Phase::Listening,
        }
    }
}

impl Conversation {
    pub fn on(&mut self, event: Event) -> Vec<Do> {
        use Phase::{Hearing, Listening, Speaking, Thinking};
        let (next, out) = match (self.phase, event) {
            // The user always has the floor.
            (Speaking, Event::Speech(true)) => (Hearing, vec![Do::Hush, Do::Begin]),
            (Listening | Thinking, Event::Speech(true)) => (Hearing, vec![Do::Begin]),
            (Hearing, Event::Speech(false)) => (Thinking, vec![Do::End]),
            (Thinking, Event::Nothing) => (Listening, vec![]),
            (Speaking, Event::Played) => (Listening, vec![]),
            // Not while the user speaks. It can be read on the screen.
            (Hearing, Event::Reply(_)) => (Hearing, vec![]),
            (Thinking, Event::Reply(s)) if s.text.is_empty() => (Thinking, vec![]),
            (phase, Event::Reply(s)) if s.text.is_empty() => (phase, vec![]),
            (_, Event::Reply(s)) => (Speaking, vec![Do::Say(s)]),
            (phase, _) => (phase, vec![]),
        };
        self.phase = next;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(s: &str) -> Spoken {
        Spoken {
            text: s.into(),
            hindi: false,
        }
    }

    #[test]
    fn a_turn_is_heard_answered_and_followed_by_the_next() {
        let mut c = Conversation::default();
        assert_eq!(c.on(Event::Speech(true)), [Do::Begin]);
        assert_eq!(c.on(Event::Speech(false)), [Do::End]);
        // A question was kept; its answer comes later.
        assert_eq!(c.on(Event::Reply(say(""))), []);
        assert_eq!(c.phase, Phase::Thinking);
        assert_eq!(c.on(Event::Reply(say("Dev."))), [Do::Say(say("Dev."))]);
        c.on(Event::Played);
        assert_eq!(c.phase, Phase::Listening);
    }

    #[test]
    fn the_user_can_interrupt() {
        let mut c = Conversation { phase: Phase::Speaking };
        assert_eq!(c.on(Event::Speech(true)), [Do::Hush, Do::Begin]);
        assert_eq!(c.on(Event::Played), [], "the end of what was cut off");
        assert_eq!(c.on(Event::Reply(say("late"))), [], "nobody talks over the user");
        assert_eq!(c.phase, Phase::Hearing);
    }

    #[test]
    fn a_cough_leads_back_to_listening() {
        let mut c = Conversation::default();
        c.on(Event::Speech(true));
        c.on(Event::Speech(false));
        c.on(Event::Nothing);
        assert_eq!(c.phase, Phase::Listening);
    }
}
