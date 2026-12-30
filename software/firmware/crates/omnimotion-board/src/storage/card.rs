//! What a microSD card says of its files. The simulated card gives the same.

extern crate alloc;

use alloc::string::String;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardError {
    /// No card in the slot, or one that does not answer.
    NoCard,
    /// It has no FAT file system on its first partition.
    NoFileSystem,
    NotFound,
    /// A name is eight letters at most, a dot, and three more.
    BadName,
    Full,
    Failed,
}

impl CardError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoCard => "no card in the slot",
            Self::NoFileSystem => "the card is not formatted as FAT",
            Self::NotFound => "no such file on the card",
            Self::BadName => "not a name for a file",
            Self::Full => "the card is full",
            Self::Failed => "the card failed",
        }
    }
}

/// A file of the card's top folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its short name, `FLOWER~1.THR`, by which it is opened.
    pub id: String,
    /// The long name a computer gave it.
    pub name: Option<String>,
    pub size: u32,
}
