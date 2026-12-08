//! Reads the files of Skyrim Special Edition that the Map is drawn from: plugins and the records
//! in them, the strings files of localized plugins, BSA archives, models and DDS textures.
//!
//! Only what a top-down map needs is decoded; everything else is skipped over.

use std::fmt;

pub mod bsa;
pub mod dds;
pub mod nif;
pub mod plugin;
pub mod records;
pub mod strings;

mod bytes;

#[cfg(any(test, feature = "write"))]
pub mod write;

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
