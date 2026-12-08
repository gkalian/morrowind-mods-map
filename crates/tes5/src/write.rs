//! Writes small files in the formats this crate reads, for tests: plugins, strings files, BSA
//! archives, models and DDS textures. Only what the readers look at is written faithfully.

use std::io::Write;

use crate::nif::Transform;
use crate::plugin::{Tag, COMPRESSED};
use crate::strings::Kind;

/// One field of a record, with an `XXXX` field before it when it is too long for its size.
pub fn field(tag: &Tag, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    if data.len() > usize::from(u16::MAX) {
        out.extend_from_slice(b"XXXX");
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&0u16.to_le_bytes());
    } else {
        out.extend_from_slice(tag);
        out.extend_from_slice(&(data.len() as u16).to_le_bytes());
    }
    out.extend_from_slice(data);
    out
}

/// A text field: the text and a zero byte.
pub fn text(tag: &Tag, value: &str) -> Vec<u8> {
    let mut data = value.as_bytes().to_vec();
    data.push(0);
    field(tag, &data)
}

/// A record of fields made with [`field`]; compressed with zlib when `flags` say so.
pub fn record(kind: &Tag, flags: u32, id: u32, fields: &[Vec<u8>]) -> Vec<u8> {
    let mut data = fields.concat();
    if flags & COMPRESSED != 0 {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&data).expect("writing to memory");
        let packed = encoder.finish().expect("writing to memory");
        let mut out = (data.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(&packed);
        data = out;
    }
    let mut out = Vec::with_capacity(data.len() + 24);
    out.extend_from_slice(kind);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&44u16.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
    out.extend_from_slice(&data);
    out
}

/// A group: `label` is a record kind for a top group, otherwise an ID or a grid position.
pub fn group(label: [u8; 4], kind: i32, contents: &[Vec<u8>]) -> Vec<u8> {
    let contents = contents.concat();
    let mut out = Vec::with_capacity(contents.len() + 24);
    out.extend_from_slice(b"GRUP");
    out.extend_from_slice(&((contents.len() + 24) as u32).to_le_bytes());
    out.extend_from_slice(&label);
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(&contents);
    out
}

/// A plugin: its header record, then the groups.
pub fn plugin(flags: u32, masters: &[&str], groups: &[Vec<u8>]) -> Vec<u8> {
    let mut fields = vec![field(b"HEDR", &[1.71f32.to_le_bytes().as_slice(), &[0; 8]].concat())];
    for master in masters {
        fields.push(text(b"MAST", master));
        fields.push(field(b"DATA", &[0; 8]));
    }
    let mut out = record(b"TES4", flags, 0, &fields);
    out.extend_from_slice(&groups.concat());
    out
}

/// A strings file.
pub fn strings(kind: Kind, texts: &[(u32, &str)]) -> Vec<u8> {
    let mut directory = Vec::new();
    let mut data = Vec::new();
    for (id, value) in texts {
        directory.extend_from_slice(&id.to_le_bytes());
        directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
        if kind == Kind::Sized {
            data.extend_from_slice(&(value.len() as u32 + 1).to_le_bytes());
        }
        data.extend_from_slice(value.as_bytes());
        data.push(0);
    }
    let mut out = (texts.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&directory);
    out.extend_from_slice(&data);
    out
}

/// A BSA archive of version 104 (zlib) or 105 (LZ4) holding `files` by their paths.
pub fn bsa(version: u32, files: &[(&str, &[u8])], compressed: bool, embedded_names: bool) -> Vec<u8> {
    type Folder<'f> = (String, Vec<(String, &'f [u8])>);
    let mut folders: Vec<Folder> = Vec::new();
    for (path, data) in files {
        let (folder, name) = path.rsplit_once('\\').unwrap_or((".", path));
        match folders.iter_mut().find(|(existing, _)| existing == folder) {
            Some((_, list)) => list.push((name.to_string(), data)),
            None => folders.push((folder.to_string(), vec![(name.to_string(), data)])),
        }
    }
    let folder_names_length: usize = folders.iter().map(|(folder, _)| folder.len() + 1).sum();
    let file_names_length: usize = files.iter().map(|(path, _)| path.rsplit('\\').next().unwrap_or(path).len() + 1).sum();
    let folder_record = if version == 105 { 24 } else { 16 };
    let mut data_offset = 36
        + folders.len() * folder_record
        + folder_names_length
        + folders.len()
        + files.len() * 16
        + file_names_length;

    let mut blobs = Vec::new();
    let mut records = Vec::new();
    let mut blocks = Vec::new();
    let mut names = Vec::new();
    for (folder, list) in &folders {
        records.extend_from_slice(&[0; 8]);
        records.extend_from_slice(&(list.len() as u32).to_le_bytes());
        if version == 105 {
            records.extend_from_slice(&[0; 4]);
            records.extend_from_slice(&0u64.to_le_bytes());
        } else {
            records.extend_from_slice(&0u32.to_le_bytes());
        }
        blocks.push(folder.len() as u8 + 1);
        blocks.extend_from_slice(folder.as_bytes());
        blocks.push(0);
        for (name, data) in list {
            let mut blob = Vec::new();
            if embedded_names {
                let full = format!("{folder}\\{name}");
                blob.push(full.len() as u8);
                blob.extend_from_slice(full.as_bytes());
            }
            if compressed {
                blob.extend_from_slice(&(data.len() as u32).to_le_bytes());
                if version == 105 {
                    let mut encoder = lz4_flex::frame::FrameEncoder::new(Vec::new());
                    encoder.write_all(data).expect("writing to memory");
                    blob.extend_from_slice(&encoder.finish().expect("writing to memory"));
                } else {
                    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                    encoder.write_all(data).expect("writing to memory");
                    blob.extend_from_slice(&encoder.finish().expect("writing to memory"));
                }
            } else {
                blob.extend_from_slice(data);
            }
            blocks.extend_from_slice(&[0; 8]);
            blocks.extend_from_slice(&(blob.len() as u32).to_le_bytes());
            blocks.extend_from_slice(&(data_offset as u32).to_le_bytes());
            data_offset += blob.len();
            blobs.extend_from_slice(&blob);
            names.extend_from_slice(name.as_bytes());
            names.push(0);
        }
    }
    let flags = 0x1 | 0x2 | if compressed { 0x4 } else { 0 } | if embedded_names { 0x100 } else { 0 };
    let mut out = b"BSA\0".to_vec();
    for value in [version, 36, flags, folders.len() as u32, files.len() as u32, folder_names_length as u32, file_names_length as u32] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&records);
    out.extend_from_slice(&blocks);
    out.extend_from_slice(&names);
    out.extend_from_slice(&blobs);
    out
}

/// A DDS texture of 32-bit pixels, red, green, blue and alpha.
pub fn dds_rgba(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    dds(width, height, 0x41, *b"\0\0\0\0", 32, [0xFF, 0xFF00, 0xFF_0000, 0xFF00_0000], pixels)
}

/// A DDS texture of blocks compressed in the format `fourcc` names, such as `DXT1`.
pub fn dds_blocks(width: u32, height: u32, fourcc: [u8; 4], blocks: &[u8]) -> Vec<u8> {
    dds(width, height, 0x4, fourcc, 0, [0; 4], blocks)
}

fn dds(width: u32, height: u32, format_flags: u32, fourcc: [u8; 4], bits: u32, masks: [u32; 4], data: &[u8]) -> Vec<u8> {
    let mut out = b"DDS ".to_vec();
    for value in [124, 0x1007, height, width, 0, 0, 1] {
        out.extend_from_slice(&u32::to_le_bytes(value));
    }
    out.extend_from_slice(&[0; 44]);
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&format_flags.to_le_bytes());
    out.extend_from_slice(&fourcc);
    out.extend_from_slice(&bits.to_le_bytes());
    for mask in masks {
        out.extend_from_slice(&mask.to_le_bytes());
    }
    out.extend_from_slice(&0x1000u32.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    out.extend_from_slice(data);
    out
}

/// What a shape of a model is made of.
#[derive(Debug, Clone, Default)]
pub struct Vertices {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[u8; 4]>,
    pub triangles: Vec<[u16; 3]>,
}

/// A model of Skyrim Special Edition. Blocks are numbered in the order they are added.
#[derive(Default)]
pub struct Nif {
    types: Vec<String>,
    strings: Vec<String>,
    blocks: Vec<(u16, Vec<u8>)>,
}

impl Nif {
    pub fn new() -> Self {
        Self::default()
    }

    fn add(&mut self, kind: &str, data: Vec<u8>) -> i32 {
        let index = match self.types.iter().position(|existing| existing == kind) {
            Some(index) => index,
            None => {
                self.types.push(kind.to_string());
                self.types.len() - 1
            }
        };
        self.blocks.push((index as u16, data));
        self.blocks.len() as i32 - 1
    }

    fn string(&mut self, value: &str) -> i32 {
        if value.is_empty() {
            return -1;
        }
        match self.strings.iter().position(|existing| existing == value) {
            Some(index) => index as i32,
            None => {
                self.strings.push(value.to_string());
                self.strings.len() as i32 - 1
            }
        }
    }

    fn named(&mut self, out: &mut Vec<u8>, name: &str) {
        let index = self.string(name);
        out.extend_from_slice(&index.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(-1i32).to_le_bytes());
    }

    fn object(&mut self, out: &mut Vec<u8>, name: &str, flags: u32, transform: Transform) {
        self.named(out, name);
        out.extend_from_slice(&flags.to_le_bytes());
        floats(out, &transform.translation);
        for row in transform.matrix {
            floats(out, &row);
        }
        out.extend_from_slice(&1f32.to_le_bytes());
        out.extend_from_slice(&(-1i32).to_le_bytes());
    }

    /// A node of `kind`, such as `NiNode` or `BSFadeNode`. For `NiSwitchNode`, `active` is the
    /// child shown.
    pub fn node(&mut self, kind: &str, name: &str, flags: u32, transform: Transform, children: &[i32], active: u32) -> i32 {
        let mut out = Vec::new();
        self.object(&mut out, name, flags, transform);
        out.extend_from_slice(&(children.len() as u32).to_le_bytes());
        for child in children {
            out.extend_from_slice(&child.to_le_bytes());
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        if kind == "NiSwitchNode" || kind == "NiLODNode" {
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&active.to_le_bytes());
        }
        self.add(kind, out)
    }

    /// A `BSTriShape` in the vertex layout of Skyrim Special Edition.
    pub fn tri_shape(&mut self, name: &str, transform: Transform, vertices: &Vertices, shader: i32, alpha: i32) -> i32 {
        let mut size = 16;
        let mut attributes = 0x1u64;
        let mut description = 0u64;
        if !vertices.uvs.is_empty() {
            description |= (size as u64 / 4) << 8;
            size += 4;
            attributes |= 0x2;
        }
        if !vertices.normals.is_empty() {
            description |= (size as u64 / 4) << 16;
            size += 4;
            attributes |= 0x8;
        }
        if !vertices.colors.is_empty() {
            description |= (size as u64 / 4) << 24;
            size += 4;
            attributes |= 0x20;
        }
        description |= (size as u64 / 4) | (attributes << 44);

        let mut out = Vec::new();
        self.object(&mut out, name, 0, transform);
        out.extend_from_slice(&[0; 16]);
        for reference in [-1, shader, alpha] {
            out.extend_from_slice(&i32::to_le_bytes(reference));
        }
        out.extend_from_slice(&description.to_le_bytes());
        out.extend_from_slice(&(vertices.triangles.len() as u16).to_le_bytes());
        out.extend_from_slice(&(vertices.positions.len() as u16).to_le_bytes());
        out.extend_from_slice(&((size * vertices.positions.len() + 6 * vertices.triangles.len()) as u32).to_le_bytes());
        for (index, position) in vertices.positions.iter().enumerate() {
            floats(&mut out, position);
            out.extend_from_slice(&[0; 4]);
            if let Some(uv) = vertices.uvs.get(index) {
                out.extend_from_slice(&half(uv[0]).to_le_bytes());
                out.extend_from_slice(&half(uv[1]).to_le_bytes());
            }
            if let Some(normal) = vertices.normals.get(index) {
                out.extend(normal.map(|value| ((value + 1.0) / 2.0 * 255.0).round() as u8));
                out.push(0);
            }
            if let Some(color) = vertices.colors.get(index) {
                out.extend_from_slice(color);
            }
        }
        for triangle in &vertices.triangles {
            for corner in triangle {
                out.extend_from_slice(&corner.to_le_bytes());
            }
        }
        self.add("BSTriShape", out)
    }

    /// An `NiTriShape` with its `NiTriShapeData`, the layout older models carry over.
    pub fn old_tri_shape(&mut self, name: &str, transform: Transform, vertices: &Vertices, shader: i32, alpha: i32) -> i32 {
        let mut data = Vec::new();
        data.extend_from_slice(&0i32.to_le_bytes());
        data.extend_from_slice(&(vertices.positions.len() as u16).to_le_bytes());
        data.extend_from_slice(&[0, 0, 1]);
        for position in &vertices.positions {
            floats(&mut data, position);
        }
        data.extend_from_slice(&u16::from(!vertices.uvs.is_empty()).to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.push(u8::from(!vertices.normals.is_empty()));
        for normal in &vertices.normals {
            floats(&mut data, normal);
        }
        data.extend_from_slice(&[0; 16]);
        data.push(u8::from(!vertices.colors.is_empty()));
        for color in &vertices.colors {
            floats(&mut data, &color.map(|value| f32::from(value) / 255.0));
        }
        for uv in &vertices.uvs {
            floats(&mut data, uv);
        }
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&(-1i32).to_le_bytes());
        data.extend_from_slice(&(vertices.triangles.len() as u16).to_le_bytes());
        data.extend_from_slice(&(vertices.triangles.len() as u32 * 3).to_le_bytes());
        data.push(1);
        for triangle in &vertices.triangles {
            for corner in triangle {
                data.extend_from_slice(&corner.to_le_bytes());
            }
        }
        data.extend_from_slice(&0u16.to_le_bytes());
        let data = self.add("NiTriShapeData", data);

        let mut out = Vec::new();
        self.object(&mut out, name, 0, transform);
        out.extend_from_slice(&data.to_le_bytes());
        out.extend_from_slice(&(-1i32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(-1i32).to_le_bytes());
        out.push(0);
        out.extend_from_slice(&shader.to_le_bytes());
        out.extend_from_slice(&alpha.to_le_bytes());
        self.add("NiTriShape", out)
    }

    pub fn texture_set(&mut self, textures: &[&str]) -> i32 {
        let mut out = (textures.len() as u32).to_le_bytes().to_vec();
        for texture in textures {
            sized(&mut out, texture);
        }
        self.add("BSShaderTextureSet", out)
    }

    pub fn lighting(&mut self, texture_set: i32, flags2: u32) -> i32 {
        let mut out = 0u32.to_le_bytes().to_vec();
        self.named(&mut out, "");
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&flags2.to_le_bytes());
        floats(&mut out, &[0.0, 0.0, 1.0, 1.0]);
        out.extend_from_slice(&texture_set.to_le_bytes());
        out.extend_from_slice(&[0; 60]);
        self.add("BSLightingShaderProperty", out)
    }

    pub fn effect(&mut self, texture: &str) -> i32 {
        let mut out = Vec::new();
        self.named(&mut out, "");
        out.extend_from_slice(&[0; 8]);
        floats(&mut out, &[0.0, 0.0, 1.0, 1.0]);
        sized(&mut out, texture);
        out.extend_from_slice(&[0; 40]);
        self.add("BSEffectShaderProperty", out)
    }

    pub fn alpha(&mut self, flags: u16, threshold: u8) -> i32 {
        let mut out = Vec::new();
        self.named(&mut out, "");
        out.extend_from_slice(&flags.to_le_bytes());
        out.push(threshold);
        self.add("NiAlphaProperty", out)
    }

    /// A block of a kind the reader does not know, which it must step over.
    pub fn unknown(&mut self, kind: &str, size: usize) -> i32 {
        self.add(kind, vec![0xAB; size])
    }

    pub fn finish(&self, roots: &[i32]) -> Vec<u8> {
        let mut out = b"Gamebryo File Format, Version 20.2.0.7\n".to_vec();
        out.extend_from_slice(&0x1402_0007u32.to_le_bytes());
        out.push(1);
        out.extend_from_slice(&12u32.to_le_bytes());
        out.extend_from_slice(&(self.blocks.len() as u32).to_le_bytes());
        out.extend_from_slice(&100u32.to_le_bytes());
        for text in ["tests", "", ""] {
            out.push(text.len() as u8 + 1);
            out.extend_from_slice(text.as_bytes());
            out.push(0);
        }
        out.extend_from_slice(&(self.types.len() as u16).to_le_bytes());
        for kind in &self.types {
            sized(&mut out, kind);
        }
        for (kind, _) in &self.blocks {
            out.extend_from_slice(&kind.to_le_bytes());
        }
        for (_, data) in &self.blocks {
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        }
        out.extend_from_slice(&(self.strings.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.strings.iter().map(String::len).max().unwrap_or(0) as u32).to_le_bytes());
        for value in &self.strings {
            sized(&mut out, value);
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        for (_, data) in &self.blocks {
            out.extend_from_slice(data);
        }
        out.extend_from_slice(&(roots.len() as u32).to_le_bytes());
        for root in roots {
            out.extend_from_slice(&root.to_le_bytes());
        }
        out
    }
}

fn floats(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

fn sized(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

/// A 16-bit floating-point number, for values in the range texture coordinates use.
fn half(value: f32) -> u16 {
    if value == 0.0 {
        return 0;
    }
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let fraction = ((bits >> 13) & 0x3FF) as u16;
    sign | ((exponent.clamp(1, 30) as u16) << 10) | fraction
}
