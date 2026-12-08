//! The records the Map is drawn from, decoded from their fields.

use crate::bytes::{ascii, Reader};
use crate::plugin::{Fields, FormId};
use crate::{Error, Result};

/// Height samples along one side of a Cell's landscape.
pub const VERTS: usize = 33;
/// Texture opacity samples along one side of a quarter of a Cell.
pub const QUARTER_VERTS: usize = 17;
/// Length of a Cell's side in game units.
pub const CELL_SIZE: f32 = 4096.0;

/// Where an exterior Cell lies in the grid of its worldspace.
pub fn cell_grid(fields: &Fields) -> Option<(i32, i32)> {
    let mut reader = Reader::new(fields.get(b"XCLC")?);
    Some((reader.i32().ok()?, reader.i32().ok()?))
}

/// Landscape of one exterior Cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Land {
    /// Heights in game units, rows from south to north.
    pub heights: Option<Box<[[f32; VERTS]; VERTS]>>,
    pub normals: Option<Box<[[[i8; 3]; VERTS]; VERTS]>>,
    pub colors: Option<Box<[[[u8; 3]; VERTS]; VERTS]>>,
    /// Texture layers of each quarter: south-west, south-east, north-west, north-east.
    pub quarters: [Quarter; 4],
}

/// The textures of a quarter of a Cell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quarter {
    /// The texture under all the others; none means the default dirt.
    pub base: Option<FormId>,
    /// Textures laid over the base, lowest first.
    pub layers: Vec<Layer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub texture: FormId,
    /// How much of the texture shows at each sample of the quarter, rows from south to north.
    pub opacity: Box<[[f32; QUARTER_VERTS]; QUARTER_VERTS]>,
}

impl Land {
    pub fn decode(fields: &Fields) -> Result<Self> {
        let heights = fields.get(b"VHGT").map(decode_heights).transpose()?;
        let normals = fields.get(b"VNML").map(|data| grid(data, |bytes| bytes.map(|b| b as i8))).transpose()?;
        let colors = fields.get(b"VCLR").map(|data| grid(data, |bytes| bytes)).transpose()?;

        let mut quarters: [Quarter; 4] = Default::default();
        let mut current: Option<(usize, usize)> = None;
        for field in fields.iter() {
            match &field.tag {
                b"BTXT" => {
                    let (texture, quarter) = texture_header(field.data)?;
                    quarters[quarter].base = (texture != FormId::NONE).then_some(texture);
                    current = None;
                }
                b"ATXT" => {
                    // Each layer is followed by its opacities, and layers come lowest first.
                    let (texture, quarter) = texture_header(field.data)?;
                    let layers = &mut quarters[quarter].layers;
                    layers.push(Layer { texture, opacity: Box::new([[0.0; QUARTER_VERTS]; QUARTER_VERTS]) });
                    current = Some((quarter, layers.len() - 1));
                }
                b"VTXT" => {
                    let Some((quarter, layer)) = current else { continue };
                    let opacity = &mut quarters[quarter].layers[layer].opacity;
                    let mut reader = Reader::new(field.data);
                    while reader.remaining() >= 8 {
                        let position = reader.u16()? as usize;
                        reader.skip(2)?;
                        let value = reader.f32()?;
                        if position < QUARTER_VERTS * QUARTER_VERTS {
                            opacity[position / QUARTER_VERTS][position % QUARTER_VERTS] = value;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(Self { heights, normals, colors, quarters })
    }
}

fn texture_header(data: &[u8]) -> Result<(FormId, usize)> {
    let mut reader = Reader::new(data);
    let texture = FormId(reader.u32()?);
    let quarter = reader.u8()? as usize;
    if quarter > 3 {
        return Err(Error::new(format!("landscape texture for quarter {quarter}")));
    }
    Ok((texture, quarter))
}

fn grid<T: Copy + Default>(data: &[u8], convert: impl Fn([u8; 3]) -> [T; 3]) -> Result<Box<[[[T; 3]; VERTS]; VERTS]>> {
    if data.len() < VERTS * VERTS * 3 {
        return Err(Error::new("a landscape field is too short"));
    }
    let mut out = Box::new([[[T::default(); 3]; VERTS]; VERTS]);
    for (index, chunk) in data.as_chunks::<3>().0.iter().take(VERTS * VERTS).enumerate() {
        out[index / VERTS][index % VERTS] = convert(*chunk);
    }
    Ok(out)
}

/// Heights are kept as steps: each row starts one step from the start of the row before, each
/// sample one step from the sample before. A step is 8 game units.
fn decode_heights(data: &[u8]) -> Result<Box<[[f32; VERTS]; VERTS]>> {
    let mut reader = Reader::new(data);
    let mut row_start = reader.f32()?;
    let steps = reader.take(VERTS * VERTS).map_err(|_| Error::new("the landscape heights are too short"))?;
    let mut heights = Box::new([[0.0; VERTS]; VERTS]);
    for y in 0..VERTS {
        let mut height = row_start;
        for x in 0..VERTS {
            height += f32::from(steps[y * VERTS + x] as i8);
            heights[y][x] = height * 8.0;
            if x == 0 {
                row_start = height;
            }
        }
    }
    Ok(heights)
}

/// A worldspace.
#[derive(Debug, Clone, PartialEq)]
pub struct World {
    pub editor_id: String,
    /// The worldspace whose landscape this one shows, if any.
    pub parent: Option<FormId>,
    /// South-west and north-east corners of the map of the worldspace, in game units.
    pub bounds: Option<([f32; 2], [f32; 2])>,
}

impl World {
    pub fn decode(fields: &Fields) -> Self {
        let point = |tag| {
            let mut reader = Reader::new(fields.get(tag)?);
            Some([reader.f32().ok()?, reader.f32().ok()?])
        };
        Self {
            editor_id: fields.editor_id().unwrap_or_default(),
            parent: fields.form_id(b"WNAM"),
            bounds: point(b"NAM0").zip(point(b"NAM9")),
        }
    }
}

/// A thing placed in a Cell.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    /// The record that says what is placed.
    pub base: FormId,
    pub position: [f32; 3],
    /// Rotation about the X, Y and Z axes, in radians.
    pub rotation: [f32; 3],
    pub scale: f32,
    /// The reference this one is enabled or disabled with.
    pub parent: Option<EnableParent>,
    /// Set on map markers.
    pub marker: Option<MapMarker>,
    /// Set on doors that lead somewhere.
    pub teleport: Option<Teleport>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnableParent {
    pub reference: FormId,
    /// Whether this reference is enabled when the parent is disabled.
    pub opposite: bool,
}

/// What the world map shows for a map marker.
#[derive(Debug, Clone, PartialEq)]
pub struct MapMarker {
    /// Field `FULL` of the reference: an ID into the strings files in localized plugins.
    pub name: Option<Name>,
    /// Kind of place, which picks the marker's icon.
    pub kind: u16,
    pub flags: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    Inline(Vec<u8>),
    Id(u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Teleport {
    /// The door on the other side.
    pub door: FormId,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
}

impl Reference {
    pub fn decode(fields: &Fields, localized: bool) -> Result<Self> {
        let base = fields.form_id(b"NAME").ok_or_else(|| Error::new("a reference without a base record"))?;
        let (position, rotation) = match fields.get(b"DATA") {
            Some(data) => {
                let mut reader = Reader::new(data);
                (reader.vec3()?, reader.vec3()?)
            }
            None => ([0.0; 3], [0.0; 3]),
        };
        let scale = fields.get(b"XSCL").and_then(|data| Reader::new(data).f32().ok()).unwrap_or(1.0);
        let parent = match fields.get(b"XESP") {
            Some(data) => {
                let mut reader = Reader::new(data);
                let reference = FormId(reader.u32()?);
                let flags = reader.u32().unwrap_or(0);
                Some(EnableParent { reference, opposite: flags & 1 != 0 })
            }
            None => None,
        };
        let teleport = match fields.get(b"XTEL") {
            Some(data) => {
                let mut reader = Reader::new(data);
                Some(Teleport { door: FormId(reader.u32()?), position: reader.vec3()?, rotation: reader.vec3()? })
            }
            None => None,
        };
        let marker = if fields.get(b"XMRK").is_some() {
            let name = fields.get(b"FULL").map(|data| {
                if localized {
                    Name::Id(Reader::new(data).u32().unwrap_or(0))
                } else {
                    Name::Inline(crate::bytes::until_zero(data).to_vec())
                }
            });
            let flags = fields.get(b"FNAM").and_then(|data| data.first().copied()).unwrap_or(0);
            let kind = fields.get(b"TNAM").and_then(|data| Reader::new(data).u16().ok()).unwrap_or(0);
            Some(MapMarker { name, kind, flags })
        } else {
            None
        };
        Ok(Self { base, position, rotation, scale, parent, marker, teleport })
    }
}

/// Map marker flag: the marker is on the map from the start.
pub const MARKER_VISIBLE: u8 = 0x1;
/// Map marker flag: players can fast travel to it once found.
pub const MARKER_CAN_TRAVEL: u8 = 0x2;

/// File names of a texture set, `TX00` to `TX07`; the first is the colour texture.
pub fn texture_set(fields: &Fields) -> Vec<String> {
    (0..8)
        .map(|index| {
            let tag = [b'T', b'X', b'0', b'0' + index];
            fields.get(&tag).map(ascii).unwrap_or_default()
        })
        .collect()
}

/// The model of a record that can be placed: `MODL`, a path under `meshes\`.
pub fn model(fields: &Fields) -> Option<String> {
    fields.get(b"MODL").map(ascii).filter(|model| !model.is_empty())
}

#[cfg(test)]
#[path = "tests/records.rs"]
mod tests;
