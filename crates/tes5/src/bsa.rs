//! BSA archives, versions 104 (Skyrim) and 105 (Skyrim Special Edition).
//!
//! The directory of folders and files is read when the archive is opened; file data is read
//! from disk only when asked for, so archives of gigabytes cost little memory.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::bytes::{until_zero, Reader};
use crate::{Error, Result};

/// Archive flag: folder names are stored.
const FOLDER_NAMES: u32 = 0x1;
/// Archive flag: file names are stored.
const FILE_NAMES: u32 = 0x2;
/// Archive flag: files are compressed unless their size says otherwise.
const COMPRESSED: u32 = 0x4;
/// Archive flag: each file's data starts with its full path.
const EMBEDDED_NAMES: u32 = 0x100;
/// Bit of a file's size that inverts the archive's compression for that file.
const TOGGLE_COMPRESSION: u32 = 0x4000_0000;

#[derive(Debug, Clone, Copy)]
struct Entry {
    offset: u64,
    size: u32,
    compressed: bool,
}

pub struct Archive {
    path: PathBuf,
    file: File,
    version: u32,
    embedded_names: bool,
    /// By lowercase path with backslashes, such as `meshes\clutter\bucket01.nif`.
    entries: HashMap<String, Entry>,
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let context = |error: Error| Error::new(format!("{}: {error}", path.display()));
        let mut file = File::open(path).map_err(|error| Error::new(format!("opening {}: {error}", path.display())))?;
        let mut head = [0u8; 36];
        file.read_exact(&mut head).map_err(|_| context(Error::new("too short to be an archive")))?;
        let mut reader = Reader::new(&head);
        if reader.array::<4>()? != *b"BSA\0" {
            return Err(context(Error::new("not a BSA archive")));
        }
        let version = reader.u32()?;
        if version != 104 && version != 105 {
            return Err(context(Error::new(format!("BSA version {version} is not one Skyrim uses"))));
        }
        let _offset = reader.u32()?;
        let flags = reader.u32()?;
        let folder_count = reader.u32()? as usize;
        let file_count = reader.u32()? as usize;
        let folder_names_length = reader.u32()? as usize;
        let file_names_length = reader.u32()? as usize;

        // The directory is everything up to the end of the file names.
        let folder_record = if version == 105 { 24 } else { 16 };
        let directory_size = folder_count * folder_record
            + folder_names_length
            + folder_count
            + file_count * 16
            + file_names_length;
        let mut directory = vec![0u8; directory_size];
        file.read_exact(&mut directory).map_err(|_| context(Error::new("the directory is cut short")))?;
        let entries = read_directory(&directory, version, flags, folder_count, file_count).map_err(context)?;

        Ok(Self {
            path: path.to_path_buf(),
            file,
            version,
            embedded_names: flags & EMBEDDED_NAMES != 0,
            entries,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn contains(&self, path: &str) -> bool {
        self.entries.contains_key(&normalize(path))
    }

    /// Paths of every file in the archive, lowercase with backslashes.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// The contents of a file, by its path inside the data files, decompressed.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let Some(entry) = self.entries.get(&normalize(path)) else { return Ok(None) };
        let context = |error: String| Error::new(format!("{}: {path}: {error}", self.path.display()));
        let mut data = vec![0u8; entry.size as usize];
        read_at(&self.file, &mut data, entry.offset).map_err(|error| context(error.to_string()))?;

        let mut start = 0;
        if self.embedded_names {
            start = 1 + *data.first().ok_or_else(|| context("empty".into()))? as usize;
        }
        let body = data.get(start..).ok_or_else(|| context("shorter than its own name".into()))?;
        if !entry.compressed {
            return Ok(Some(body.to_vec()));
        }
        let mut reader = Reader::new(body);
        let size = reader.u32().map_err(|error| context(error.to_string()))? as usize;
        let packed = &body[4..];
        let mut out = Vec::with_capacity(size);
        if self.version == 105 {
            lz4_flex::frame::FrameDecoder::new(packed).read_to_end(&mut out)
        } else {
            flate2::read::ZlibDecoder::new(packed).read_to_end(&mut out)
        }
        .map_err(|error| context(format!("decompressing: {error}")))?;
        Ok(Some(out))
    }
}

fn read_directory(
    bytes: &[u8],
    version: u32,
    flags: u32,
    folder_count: usize,
    file_count: usize,
) -> Result<HashMap<String, Entry>> {
    if flags & FOLDER_NAMES == 0 || flags & FILE_NAMES == 0 {
        return Err(Error::new("archives without folder and file names are not supported"));
    }
    let mut reader = Reader::new(bytes);
    let mut counts = Vec::with_capacity(folder_count);
    for _ in 0..folder_count {
        reader.skip(8)?;
        counts.push(reader.u32()? as usize);
        reader.skip(if version == 105 { 12 } else { 4 })?;
    }
    let mut files = Vec::with_capacity(file_count);
    for count in counts {
        let length = reader.u8()? as usize;
        let folder = String::from_utf8_lossy(until_zero(reader.take(length)?)).into_owned();
        for _ in 0..count {
            reader.skip(8)?;
            let size = reader.u32()?;
            let offset = u64::from(reader.u32()?);
            let compressed = (flags & COMPRESSED != 0) != (size & TOGGLE_COMPRESSION != 0);
            files.push((folder.clone(), Entry { offset, size: size & !(TOGGLE_COMPRESSION | 0x8000_0000), compressed }));
        }
    }
    let names = &bytes[reader.position()..];
    let mut entries = HashMap::with_capacity(files.len());
    for ((folder, entry), name) in files.into_iter().zip(names.split(|&b| b == 0)) {
        let name = String::from_utf8_lossy(name);
        let path = if folder.is_empty() || folder == "." { name.into_owned() } else { format!("{folder}\\{name}") };
        entries.insert(normalize(&path), entry);
    }
    Ok(entries)
}

fn normalize(path: &str) -> String {
    path.replace('/', "\\").trim_start_matches('\\').to_ascii_lowercase()
}

#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buffer, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buffer: &mut [u8], mut offset: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut filled = 0;
    while filled < buffer.len() {
        let read = file.seek_read(&mut buffer[filled..], offset)?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        filled += read;
        offset += read as u64;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/bsa.rs"]
mod tests;
