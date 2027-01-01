use crate::when::{self, Date, Moment, Time};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Task,
    Note,
    Journal,
    Reminder,
    Question,
    /// Something outside of this app. It is shown and never carried out.
    Action,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Task,
        Self::Note,
        Self::Journal,
        Self::Reminder,
        Self::Question,
        Self::Action,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Note => "note",
            Self::Journal => "journal",
            Self::Reminder => "reminder",
            Self::Question => "question",
            Self::Action => "action",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    pub const fn has_date(self) -> bool {
        matches!(self, Self::Task | Self::Reminder | Self::Action)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Voice,
    Typed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UtteranceState {
    /// Kept, not sorted yet. It is sorted as soon as the server answers.
    Waiting,
    Sorted,
    /// The user has to file it: the model gave no usable answer, or the filing was undone.
    Held,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Utterance {
    pub id: i64,
    /// Exactly what was said or typed.
    pub text: String,
    pub source: Source,
    pub created: Moment,
    pub state: UtteranceState,
    /// Why it is held.
    pub note: Option<String>,
    /// The speech model was not sure of the words.
    pub unsure: bool,
    /// The user named the bucket.
    pub forced: Option<Kind>,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub utterance: Option<i64>,
    pub kind: Kind,
    pub text: String,
    /// The words it comes from.
    pub quote: Option<String>,
    pub date: Option<Date>,
    pub time: Option<Time>,
    /// The model was guessing, or its words cannot be found in what was said.
    pub doubt: bool,
    /// For an action: the text that would be sent, for copying.
    pub draft: Option<String>,
    pub answer: Option<String>,
    /// Items that the answer is taken from.
    #[serde(default)]
    pub cites: Vec<i64>,
    pub created: Moment,
    pub done: Option<Moment>,
    pub fired: Option<Moment>,
    pub deleted: bool,
}

/// What an item wants from the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Time,
    Confirm,
    Check,
}

impl Item {
    /// When a reminder goes off. One without a time goes off in the morning.
    pub fn rings(&self) -> Option<Moment> {
        if self.kind != Kind::Reminder || self.done.is_some() || self.deleted {
            return None;
        }
        let morning = self.date?.and_time(when::MORNING);
        match self.time {
            Some(t) => Some(self.date?.and_time(t)),
            // Said after that morning: only the user knows when.
            None => (morning > self.created).then_some(morning),
        }
    }

    pub fn need(&self) -> Option<Need> {
        if self.done.is_some() || self.deleted {
            return None;
        }
        match self.kind {
            Kind::Reminder if self.rings().is_none() => Some(Need::Time),
            Kind::Action => Some(Need::Confirm),
            _ => self.doubt.then_some(Need::Check),
        }
    }
}

/// A change by the user. What is left out stays.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Change {
    pub kind: Option<Kind>,
    pub text: Option<String>,
    /// Empty takes the date away.
    pub date: Option<String>,
    pub time: Option<String>,
    pub done: Option<bool>,
    /// The user has looked at it.
    pub checked: Option<bool>,
}

/// The journal and the standup of a day.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub day: Date,
    pub journal: String,
    pub standup: String,
    pub journal_edited: bool,
    pub standup_edited: bool,
    /// Without the language model it is a plain list.
    pub plain: bool,
    pub made: Moment,
    /// Something was added or changed since.
    pub stale: bool,
}
