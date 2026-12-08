//! Strings files of a localized plugin: `.STRINGS`, `.DLSTRINGS` and `.ILSTRINGS`.
//!
//! Each holds a directory of IDs and offsets, then the text. In `.STRINGS` each text ends with
//! a zero byte; in the other two each starts with its length.

use std::collections::HashMap;
use std::path::Path;

use crate::bytes::{until_zero, Reader};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Names: `.STRINGS`.
    Plain,
    /// Descriptions and dialogue: `.DLSTRINGS` and `.ILSTRINGS`.
    Sized,
}

impl Kind {
    /// The kind a file name's extension names.
    pub fn of(file_name: &str) -> Option<Self> {
        let ext = file_name.rsplit_once('.')?.1.to_ascii_lowercase();
        match ext.as_str() {
            "strings" => Some(Self::Plain),
            "dlstrings" | "ilstrings" => Some(Self::Sized),
            _ => None,
        }
    }
}

/// Text by ID, still in the bytes of the file: what encoding they are in depends on the language.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Strings {
    texts: HashMap<u32, Vec<u8>>,
}

impl Strings {
    pub fn from_path(path: &Path) -> Result<Self> {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let kind = Kind::of(name).ok_or_else(|| Error::new(format!("{} is not a strings file", path.display())))?;
        let bytes = std::fs::read(path).map_err(|error| Error::new(format!("reading {}: {error}", path.display())))?;
        Self::from_bytes(&bytes, kind).map_err(|error| Error::new(format!("{}: {error}", path.display())))
    }

    pub fn from_bytes(bytes: &[u8], kind: Kind) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let count = reader.u32()? as usize;
        let size = reader.u32()? as usize;
        let mut directory = Vec::with_capacity(count);
        for _ in 0..count {
            directory.push((reader.u32()?, reader.u32()? as usize));
        }
        let data = reader.take(size).map_err(|_| Error::new("the text runs past the end of the file"))?;

        let mut texts = HashMap::with_capacity(count);
        for (id, offset) in directory {
            let rest = data.get(offset..).ok_or_else(|| Error::new(format!("string {id} starts past the end of the text")))?;
            let text = match kind {
                Kind::Plain => until_zero(rest),
                Kind::Sized => {
                    let mut reader = Reader::new(rest);
                    let length = reader.u32()? as usize;
                    until_zero(reader.take(length).map_err(|_| Error::new(format!("string {id} runs past the end")))?)
                }
            };
            texts.insert(id, text.to_vec());
        }
        Ok(Self { texts })
    }

    pub fn get(&self, id: u32) -> Option<&[u8]> {
        self.texts.get(&id).map(Vec::as_slice)
    }

    /// Adds the texts of another file, which win over the ones already here.
    pub fn extend(&mut self, other: Self) {
        self.texts.extend(other.texts);
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}

/// Path inside the data files of a plugin's strings file, such as
/// `strings\skyrim_english.strings`.
pub fn file_name(plugin: &str, language: &str, kind_ext: &str) -> String {
    let stem = plugin.rsplit_once('.').map_or(plugin, |(stem, _)| stem);
    format!("strings\\{}_{}.{}", stem.to_ascii_lowercase(), language.to_ascii_lowercase(), kind_ext.to_ascii_lowercase())
}

#[cfg(test)]
#[path = "tests/strings.rs"]
mod tests;
