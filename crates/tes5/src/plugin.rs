//! Plugins: `.esm`, `.esp` and `.esl` files.
//!
//! A plugin is a header record followed by groups of records. Records hold fields; a record may
//! keep its fields compressed with zlib. Groups nest: a worldspace holds blocks of Cells, a Cell
//! holds the things placed in it.

use std::borrow::Cow;
use std::io::Read;
use std::path::Path;

use flate2::read::ZlibDecoder;

use crate::bytes::{ascii, Reader};
use crate::{Error, Result};

const HEADER: usize = 24;
const GROUP: [u8; 4] = *b"GRUP";

/// Record flag: the plugin is a master file.
pub const MASTER: u32 = 0x1;
/// Record flag: the record was deleted by this plugin.
pub const DELETED: u32 = 0x20;
/// Header flag: names are kept in strings files and fields hold only their IDs.
pub const LOCALIZED: u32 = 0x80;
/// Header flag: the plugin is a light master, whose records live in a smaller range of IDs.
pub const LIGHT: u32 = 0x200;
/// Record flag: the fields are compressed.
pub const COMPRESSED: u32 = 0x0004_0000;

/// Group of the children of a worldspace, labelled with the worldspace's ID.
const WORLD_CHILDREN: i32 = 1;
/// Group of the children of a Cell, labelled with the Cell's ID.
const CELL_CHILDREN: i32 = 6;
const CELL_PERSISTENT: i32 = 8;
const CELL_TEMPORARY: i32 = 9;

/// Four-letter name of a record or a field, such as `CELL` or `EDID`.
pub type Tag = [u8; 4];

/// ID of a record as written in a plugin. Its top byte says which file defined the record: an
/// index into the plugin's masters, or the plugin itself when it is past the last master.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FormId(pub u32);

impl FormId {
    pub const NONE: Self = Self(0);

    pub fn file(self) -> usize {
        (self.0 >> 24) as usize
    }

    pub fn object(self) -> u32 {
        self.0 & 0x00FF_FFFF
    }
}

/// What the header record says about a plugin.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Header {
    pub flags: u32,
    pub version: f32,
    pub author: String,
    pub description: String,
    /// File names of the plugins this one builds on, in the order its IDs refer to them.
    pub masters: Vec<String>,
}

impl Header {
    pub fn is_master(&self) -> bool {
        self.flags & MASTER != 0
    }

    pub fn is_localized(&self) -> bool {
        self.flags & LOCALIZED != 0
    }

    pub fn is_light(&self) -> bool {
        self.flags & LIGHT != 0
    }

    /// File name of the plugin that defined the record with `id`; `own` is this plugin's name.
    /// The name and [`FormId::object`] together name a record across a whole load order.
    pub fn owner<'h>(&'h self, id: FormId, own: &'h str) -> &'h str {
        self.masters.get(id.file()).map_or(own, String::as_str)
    }
}

/// A plugin read into memory. Records are decoded only as they are walked.
pub struct Plugin {
    pub header: Header,
    bytes: Vec<u8>,
    /// Where the groups start, past the header record.
    body: usize,
}

impl Plugin {
    pub fn from_path(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|error| Error::new(format!("reading {}: {error}", path.display())))?;
        Self::from_bytes(bytes).map_err(|error| Error::new(format!("{}: {error}", path.display())))
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let (record, body) = read_record(&bytes, 0)?;
        if &record.kind != b"TES4" {
            return Err(Error::new("not a Skyrim plugin: it does not start with a TES4 record"));
        }
        let mut header = Header { flags: record.flags, ..Header::default() };
        for field in record.fields()?.iter() {
            match &field.tag {
                b"HEDR" => header.version = Reader::new(field.data).f32()?,
                b"CNAM" => header.author = ascii(field.data),
                b"SNAM" => header.description = ascii(field.data),
                b"MAST" => header.masters.push(ascii(field.data)),
                _ => {}
            }
        }
        Ok(Self { header, bytes, body })
    }

    /// Every record past the header, each with the worldspace and the Cell it sits in.
    pub fn records(&self) -> Records<'_> {
        Records { plugin: self, position: self.body, groups: Vec::new(), only: None }
    }

    /// Records in the top groups of the given kinds only; the other groups are skipped unread.
    pub fn records_of<'p>(&'p self, kinds: &'p [Tag]) -> Records<'p> {
        Records { plugin: self, position: self.body, groups: Vec::new(), only: Some(kinds) }
    }
}

/// One record, its fields still as the plugin keeps them.
#[derive(Clone)]
pub struct Record<'a> {
    pub kind: Tag,
    pub flags: u32,
    pub id: FormId,
    data: &'a [u8],
}

impl<'a> Record<'a> {
    pub fn is_deleted(&self) -> bool {
        self.flags & DELETED != 0
    }

    /// The fields of the record, decompressed when need be.
    pub fn fields(&self) -> Result<Fields<'a>> {
        let data = if self.flags & COMPRESSED != 0 {
            let mut reader = Reader::new(self.data);
            let size = reader.u32()? as usize;
            let mut out = Vec::with_capacity(size);
            ZlibDecoder::new(&self.data[4..])
                .read_to_end(&mut out)
                .map_err(|error| Error::new(format!("{} {:08X}: decompressing: {error}", tag_text(&self.kind), self.id.0)))?;
            Cow::Owned(out)
        } else {
            Cow::Borrowed(self.data)
        };
        let list = split_fields(&data)
            .map_err(|error| Error::new(format!("{} {:08X}: {error}", tag_text(&self.kind), self.id.0)))?;
        Ok(Fields { data, list })
    }
}

/// The fields of one record, in the order they were written.
pub struct Fields<'a> {
    data: Cow<'a, [u8]>,
    list: Vec<(Tag, usize, usize)>,
}

/// One field of a record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Field<'f> {
    pub tag: Tag,
    pub data: &'f [u8],
}

impl Fields<'_> {
    pub fn iter(&self) -> impl Iterator<Item = Field<'_>> {
        self.list.iter().map(|&(tag, start, end)| Field { tag, data: &self.data[start..end] })
    }

    /// The first field with `tag`.
    pub fn get(&self, tag: &Tag) -> Option<&[u8]> {
        self.iter().find(|field| &field.tag == tag).map(|field| field.data)
    }

    /// Every field with `tag`.
    pub fn all<'s>(&'s self, tag: &'s Tag) -> impl Iterator<Item = &'s [u8]> + 's {
        self.iter().filter(move |field| &field.tag == tag).map(|field| field.data)
    }

    /// The editor ID of the record.
    pub fn editor_id(&self) -> Option<String> {
        self.get(b"EDID").map(ascii)
    }

    /// A field that holds the ID of another record.
    pub fn form_id(&self, tag: &Tag) -> Option<FormId> {
        self.get(tag).and_then(|data| Reader::new(data).u32().ok()).map(FormId)
    }

    /// A name or other text shown to players, such as `FULL`.
    pub fn text(&self, tag: &Tag, localized: bool) -> Option<Text<'_>> {
        let data = self.get(tag)?;
        Some(if localized {
            Text::Id(Reader::new(data).u32().ok()?)
        } else {
            Text::Inline(crate::bytes::until_zero(data))
        })
    }
}

/// Text shown to players: in a localized plugin only an ID into its strings files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text<'a> {
    Inline(&'a [u8]),
    Id(u32),
}

/// A record and where it sits.
#[derive(Clone)]
pub struct Located<'a> {
    pub record: Record<'a>,
    /// The worldspace whose children hold the record.
    pub world: Option<FormId>,
    /// The Cell whose children hold the record.
    pub cell: Option<FormId>,
    /// Whether the record is among the persistent children of its Cell.
    pub persistent: bool,
}

struct Open {
    end: usize,
    kind: i32,
    label: u32,
}

/// Walks the records of a plugin in file order.
pub struct Records<'p> {
    plugin: &'p Plugin,
    position: usize,
    groups: Vec<Open>,
    only: Option<&'p [Tag]>,
}

impl<'p> Iterator for Records<'p> {
    type Item = Result<Located<'p>>;

    fn next(&mut self) -> Option<Self::Item> {
        let bytes = &self.plugin.bytes;
        loop {
            while self.groups.last().is_some_and(|group| self.position >= group.end) {
                self.groups.pop();
            }
            if self.position >= bytes.len() {
                return None;
            }
            if bytes.len() - self.position < HEADER {
                self.position = bytes.len();
                return Some(Err(Error::new("a record header is cut short at the end of the file")));
            }
            let head = &bytes[self.position..self.position + HEADER];
            if head[..4] == GROUP {
                let mut reader = Reader::new(&head[4..]);
                let size = reader.u32().ok()? as usize;
                let label = reader.u32().ok()?;
                let kind = reader.i32().ok()?;
                let end = self.position + size;
                if size < HEADER || end > bytes.len() {
                    self.position = bytes.len();
                    return Some(Err(Error::new(format!("a group at byte {} runs past the end of the file", self.position))));
                }
                let skip = self.groups.is_empty()
                    && self.only.is_some_and(|only| !only.contains(&label.to_le_bytes()));
                if skip {
                    self.position = end;
                } else {
                    self.groups.push(Open { end, kind, label });
                    self.position += HEADER;
                }
                continue;
            }
            return Some(match read_record(bytes, self.position) {
                Ok((record, next)) => {
                    self.position = next;
                    let label = |kinds: &[i32]| {
                        self.groups.iter().rev().find(|group| kinds.contains(&group.kind)).map(|group| FormId(group.label))
                    };
                    let persistent = self.groups.last().is_some_and(|group| group.kind == CELL_PERSISTENT);
                    Ok(Located {
                        record,
                        world: label(&[WORLD_CHILDREN]),
                        cell: label(&[CELL_CHILDREN, CELL_PERSISTENT, CELL_TEMPORARY]),
                        persistent,
                    })
                }
                Err(error) => {
                    self.position = bytes.len();
                    Err(error)
                }
            });
        }
    }
}

fn read_record(bytes: &[u8], at: usize) -> Result<(Record<'_>, usize)> {
    let mut reader = Reader::new(&bytes[at..]);
    let kind = reader.array::<4>()?;
    let size = reader.u32()? as usize;
    let flags = reader.u32()?;
    let id = FormId(reader.u32()?);
    reader.skip(8)?;
    let data = reader
        .take(size)
        .map_err(|_| Error::new(format!("{} {:08X} runs past the end of the file", tag_text(&kind), id.0)))?;
    Ok((Record { kind, flags, id, data }, at + HEADER + size))
}

/// Splits record data into fields. A field longer than a 16-bit size can say is preceded by an
/// `XXXX` field that holds its real size.
fn split_fields(data: &[u8]) -> Result<Vec<(Tag, usize, usize)>> {
    let mut reader = Reader::new(data);
    let mut list = Vec::new();
    let mut large = None;
    while reader.remaining() > 0 {
        let tag = reader.array::<4>()?;
        let size = reader.u16()? as usize;
        let size = large.take().unwrap_or(size);
        let start = reader.position();
        reader.take(size).map_err(|_| Error::new(format!("field {} runs past the end of its record", tag_text(&tag))))?;
        if &tag == b"XXXX" {
            large = Some(Reader::new(&data[start..start + size]).u32()? as usize);
        } else {
            list.push((tag, start, start + size));
        }
    }
    Ok(list)
}

pub(crate) fn tag_text(tag: &Tag) -> String {
    String::from_utf8_lossy(tag).into_owned()
}

#[cfg(test)]
#[path = "tests/plugin.rs"]
mod tests;
