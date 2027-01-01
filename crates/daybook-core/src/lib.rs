//! What Daybook knows and does, without sound or windows.
//!
//! Words come in through [`Engine::hear`] and are kept as they are before anything else happens. A language model on the
//! owner's network then only fills in a form ([`sort`]); code checks the form and does the work. Nothing here can run a
//! command, send anything or open anything: what would need that becomes an item of the kind `action`, which waits for
//! the user and is never carried out by this version.

mod ask;
pub mod converse;
mod engine;
mod model;
mod page;
mod server;
pub mod sort;
mod store;
mod text;
pub mod voice;
pub mod when;
pub mod wire;

pub use engine::{Board, Day, Engine, Hooks, Shown, Status, Work};
pub use ew_intel::{Client, Config, Fault, Form, Model};
pub use model::{Change, Item, Kind, Need, Page, Source, Utterance, UtteranceState};
pub use server::{ServerChoice, load_server};
pub use store::{Settings, Store};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the database: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("a stored value cannot be read: {0}")]
    Stored(#[from] serde_json::Error),
    /// What the user asked for is not possible, in words for the user.
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Server(#[from] Fault),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn refused<T>(why: &str) -> Result<T> {
    Err(Error::Refused(why.to_owned()))
}
