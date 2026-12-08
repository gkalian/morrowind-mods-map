//! Models: NIF files of Skyrim Special Edition, version 20.2.0.7 with Bethesda version 100.
//!
//! Only the parts that show what a model looks like from above are decoded: nodes and their
//! transforms, triangle shapes, and the textures and transparency of their surfaces. The header
//! gives the size of every block, so blocks of any other kind are stepped over.

use std::collections::HashSet;

use crate::bytes::Reader;
use crate::{Error, Result};

const VERSION: u32 = 0x1402_0007;

/// Vertex attribute flags of a `BSTriShape`.
const HAS_POSITION: u16 = 0x1;
const HAS_UV: u16 = 0x2;
const HAS_NORMAL: u16 = 0x8;
const HAS_COLOR: u16 = 0x20;

/// Object flag: the object is hidden.
const HIDDEN: u32 = 0x1;
/// Shader flag 2: the surface is tinted by its vertex colours.
const VERTEX_COLORS: u32 = 0x20;
/// Geometry data flag: tangents and bitangents follow the normals.
const HAS_TANGENTS: u16 = 0x1000;

/// Places points of a child in the space of its parent: `matrix * point + translation`, where
/// the matrix holds both rotation and scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub matrix: [[f32; 3]; 3],
    pub translation: [f32; 3],
}

impl Transform {
    pub const IDENTITY: Self = Self { matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], translation: [0.0; 3] };

    pub fn apply(&self, point: [f32; 3]) -> [f32; 3] {
        let turned = self.turn(point);
        [turned[0] + self.translation[0], turned[1] + self.translation[1], turned[2] + self.translation[2]]
    }

    /// Rotates and scales a direction, leaving out the translation.
    pub fn turn(&self, v: [f32; 3]) -> [f32; 3] {
        let m = &self.matrix;
        [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ]
    }

    /// This transform applied after `child`.
    pub fn then(&self, child: &Self) -> Self {
        let mut matrix = [[0.0; 3]; 3];
        for (row, out) in matrix.iter_mut().enumerate() {
            for (column, cell) in out.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.matrix[row][k] * child.matrix[k][column]).sum();
            }
        }
        Self { matrix, translation: self.apply(child.translation) }
    }
}

/// What every object placed in a model has: a name, flags and where it sits in its parent.
#[derive(Debug, Clone, PartialEq)]
struct Object {
    name: String,
    flags: u32,
    transform: Transform,
}

#[derive(Debug, Clone, PartialEq)]
struct Node {
    object: Object,
    children: Vec<i32>,
    /// For nodes that show one child at a time: the child shown.
    only: Option<usize>,
}

/// Triangles with what they look like, in the space of the shape.
#[derive(Debug, Clone, Default, PartialEq)]
struct Mesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    triangles: Vec<[u32; 3]>,
}

#[derive(Debug, Clone, PartialEq)]
enum MeshSource {
    Inline(Mesh),
    /// The block that holds the mesh.
    Block(i32),
}

#[derive(Debug, Clone, PartialEq)]
struct Geometry {
    object: Object,
    mesh: MeshSource,
    shader: i32,
    alpha: i32,
}

#[derive(Debug, Clone, PartialEq)]
enum Block {
    Node(Node),
    Geometry(Geometry),
    Mesh(Mesh),
    Lighting { texture_set: i32, flags2: u32 },
    Effect { texture: String },
    TextureSet(Vec<String>),
    Alpha { flags: u16, threshold: u8 },
    Other,
}

/// One surface of a model, moved into the model's own space.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    /// Empty when the shape has none.
    pub normals: Vec<[f32; 3]>,
    /// Empty when the shape has none.
    pub uvs: Vec<[f32; 2]>,
    /// Red, green, blue and alpha from 0 to 1; empty when the surface is not tinted by them.
    pub colors: Vec<[f32; 4]>,
    pub triangles: Vec<[u32; 3]>,
    /// Path of the colour texture, as the model names it.
    pub texture: Option<String>,
    /// Pixels of the texture below this alpha are holes in the surface.
    pub cutout: Option<u8>,
    /// Whether the surface is see-through, blended over what is behind it.
    pub blended: bool,
    /// Whether the surface is a glow, a beam of light or another effect rather than a solid.
    pub effect: bool,
}

/// A model read from a NIF file.
pub struct Nif {
    blocks: Vec<Block>,
    roots: Vec<i32>,
}

impl Nif {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(bytes);
        let line_end = bytes.iter().take(64).position(|&b| b == b'\n').ok_or_else(|| Error::new("not a NIF file"))?;
        let line = String::from_utf8_lossy(&bytes[..line_end]).into_owned();
        reader.skip(line_end + 1)?;
        let version = reader.u32()?;
        if version != VERSION {
            return Err(Error::new(format!("{line}: only NIF version 20.2.0.7 is supported")));
        }
        reader.skip(1)?;
        let _user_version = reader.u32()?;
        let block_count = reader.u32()? as usize;
        let bs_version = reader.u32()?;
        if bs_version != 100 {
            return Err(Error::new(format!("Bethesda NIF version {bs_version}: only 100, Skyrim Special Edition, is supported")));
        }
        for _ in 0..3 {
            let length = reader.u8()? as usize;
            reader.skip(length)?;
        }
        let type_count = reader.u16()? as usize;
        let mut types = Vec::with_capacity(type_count);
        for _ in 0..type_count {
            types.push(sized_string(&mut reader)?);
        }
        let mut block_types = Vec::with_capacity(block_count);
        for _ in 0..block_count {
            block_types.push((reader.u16()? & 0x7FFF) as usize);
        }
        let mut sizes = Vec::with_capacity(block_count);
        for _ in 0..block_count {
            sizes.push(reader.u32()? as usize);
        }
        let string_count = reader.u32()? as usize;
        reader.skip(4)?;
        let mut strings = Vec::with_capacity(string_count);
        for _ in 0..string_count {
            strings.push(sized_string(&mut reader)?);
        }
        let group_count = reader.u32()? as usize;
        reader.skip(group_count * 4)?;

        let mut blocks = Vec::with_capacity(block_count);
        for (index, (&kind, &size)) in block_types.iter().zip(&sizes).enumerate() {
            let data = reader.take(size).map_err(|_| Error::new(format!("block {index} runs past the end of the file")))?;
            let kind = types.get(kind).map_or("", String::as_str);
            let block = read_block(kind, data, &strings)
                .map_err(|error| Error::new(format!("block {index} ({kind}): {error}")))?;
            blocks.push(block);
        }
        let mut roots = Vec::new();
        if let Ok(count) = reader.u32() {
            for _ in 0..count {
                roots.push(reader.i32()?);
            }
        }
        if roots.is_empty() && !blocks.is_empty() {
            roots.push(0);
        }
        Ok(Self { blocks, roots })
    }

    /// The visible surfaces of the model. Hidden objects, editor markers and the versions of a
    /// switching node that are not shown are left out.
    pub fn shapes(&self) -> Vec<Shape> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for &root in &self.roots {
            self.walk(root, Transform::IDENTITY, &mut seen, &mut out);
        }
        out
    }

    fn block(&self, index: i32) -> Option<&Block> {
        usize::try_from(index).ok().and_then(|index| self.blocks.get(index))
    }

    fn walk(&self, index: i32, parent: Transform, seen: &mut HashSet<i32>, out: &mut Vec<Shape>) {
        // A broken file could make a node its own descendant.
        if !seen.insert(index) {
            return;
        }
        let object = match self.block(index) {
            Some(Block::Node(node)) => &node.object,
            Some(Block::Geometry(geometry)) => &geometry.object,
            _ => return,
        };
        if object.flags & HIDDEN != 0 || object.name.to_ascii_lowercase().contains("editormarker") {
            return;
        }
        let transform = parent.then(&object.transform);
        match self.block(index) {
            Some(Block::Node(node)) => {
                for (position, &child) in node.children.iter().enumerate() {
                    if node.only.is_none_or(|only| only == position) {
                        self.walk(child, transform, seen, out);
                    }
                }
            }
            Some(Block::Geometry(geometry)) => {
                if let Some(shape) = self.shape(geometry, &transform) {
                    out.push(shape);
                }
            }
            _ => {}
        }
    }

    fn shape(&self, geometry: &Geometry, transform: &Transform) -> Option<Shape> {
        let mesh = match &geometry.mesh {
            MeshSource::Inline(mesh) => mesh,
            MeshSource::Block(index) => match self.block(*index) {
                Some(Block::Mesh(mesh)) => mesh,
                _ => return None,
            },
        };
        if mesh.positions.is_empty() || mesh.triangles.is_empty() {
            return None;
        }
        let mut shape = Shape {
            name: geometry.object.name.clone(),
            positions: mesh.positions.iter().map(|&p| transform.apply(p)).collect(),
            normals: mesh.normals.iter().map(|&n| normalize(transform.turn(n))).collect(),
            uvs: mesh.uvs.clone(),
            triangles: mesh.triangles.clone(),
            ..Shape::default()
        };
        match self.block(geometry.shader) {
            Some(Block::Lighting { texture_set, flags2 }) => {
                if let Some(Block::TextureSet(textures)) = self.block(*texture_set) {
                    shape.texture = textures.first().filter(|texture| !texture.is_empty()).cloned();
                }
                if flags2 & VERTEX_COLORS != 0 {
                    shape.colors = mesh.colors.clone();
                }
            }
            Some(Block::Effect { texture }) => {
                shape.effect = true;
                shape.texture = Some(texture.clone()).filter(|texture| !texture.is_empty());
            }
            _ => {}
        }
        if let Some(&Block::Alpha { flags, threshold }) = self.block(geometry.alpha) {
            shape.blended = flags & 0x1 != 0;
            shape.cutout = (flags & 0x200 != 0).then_some(threshold);
        }
        Some(shape)
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length > 0.0 {
        v.map(|c| c / length)
    } else {
        v
    }
}

fn sized_string(reader: &mut Reader) -> Result<String> {
    let length = reader.u32()? as usize;
    Ok(String::from_utf8_lossy(reader.take(length)?).into_owned())
}

/// A name, kept as an index into the header's strings.
fn name(reader: &mut Reader, strings: &[String]) -> Result<String> {
    let index = reader.i32()?;
    Ok(usize::try_from(index).ok().and_then(|index| strings.get(index)).cloned().unwrap_or_default())
}

fn refs(reader: &mut Reader) -> Result<Vec<i32>> {
    let count = reader.u32()? as usize;
    if count > reader.remaining() / 4 {
        return Err(Error::new("a list of references runs past the end of its block"));
    }
    (0..count).map(|_| reader.i32()).collect()
}

/// Name, extra data and controller, which every block that can be named has.
fn named(reader: &mut Reader, strings: &[String]) -> Result<String> {
    let name = name(reader, strings)?;
    refs(reader)?;
    reader.skip(4)?;
    Ok(name)
}

fn object(reader: &mut Reader, strings: &[String]) -> Result<Object> {
    let name = named(reader, strings)?;
    let flags = reader.u32()?;
    let translation = reader.vec3()?;
    let mut rotation = [[0.0; 3]; 3];
    for row in &mut rotation {
        *row = reader.vec3()?;
    }
    let scale = reader.f32()?;
    reader.skip(4)?;
    let matrix = rotation.map(|row| row.map(|value| value * scale));
    Ok(Object { name, flags, transform: Transform { matrix, translation } })
}

fn read_block(kind: &str, data: &[u8], strings: &[String]) -> Result<Block> {
    let mut reader = Reader::new(data);
    let reader = &mut reader;
    Ok(match kind {
        "BSTriShape" | "BSMeshLODTriShape" | "BSSubIndexTriShape" => tri_shape(reader, strings)?,
        "NiTriShape" | "NiTriStrips" | "BSLODTriShape" => {
            let object = object(reader, strings)?;
            let data = reader.i32()?;
            reader.skip(4)?;
            let materials = reader.u32()? as usize;
            reader.skip(materials * 8 + 4 + 1)?;
            let (shader, alpha) = (reader.i32()?, reader.i32()?);
            Block::Geometry(Geometry { object, mesh: MeshSource::Block(data), shader, alpha })
        }
        "NiTriShapeData" | "NiTriStripsData" => Block::Mesh(geometry_data(reader, kind == "NiTriStripsData")?),
        "BSLightingShaderProperty" => {
            reader.skip(4)?;
            named(reader, strings)?;
            reader.skip(4)?;
            let flags2 = reader.u32()?;
            reader.skip(16)?;
            Block::Lighting { texture_set: reader.i32()?, flags2 }
        }
        "BSEffectShaderProperty" => {
            named(reader, strings)?;
            reader.skip(8 + 16)?;
            Block::Effect { texture: sized_string(reader)? }
        }
        "BSShaderTextureSet" => {
            let count = reader.u32()? as usize;
            let mut textures = Vec::with_capacity(count.min(16));
            for _ in 0..count {
                textures.push(sized_string(reader)?);
            }
            Block::TextureSet(textures)
        }
        "NiAlphaProperty" => {
            named(reader, strings)?;
            Block::Alpha { flags: reader.u16()?, threshold: reader.u8()? }
        }
        // Kinds of node; particle systems are left out, and so is extra data that is named like
        // a node, such as `BSFurnitureMarkerNode`.
        "NiNode" | "BSFadeNode" | "BSLeafAnimNode" | "BSMultiBoundNode" | "BSOrderedNode" | "BSValueNode"
        | "BSTreeNode" | "BSRangeNode" | "BSBlastNode" | "BSDamageStage" | "BSDebrisNode" | "NiBillboardNode"
        | "NiSortAdjustNode" | "BSFaceGenNiNode" | "NiSwitchNode" | "NiLODNode" => {
            let object = object(reader, strings)?;
            let children = refs(reader)?;
            refs(reader)?;
            let only = match kind {
                // Of the versions made for different distances, the first is the detailed one.
                "NiLODNode" => Some(0),
                "NiSwitchNode" => {
                    reader.skip(2)?;
                    Some(reader.u32()? as usize)
                }
                _ => None,
            };
            Block::Node(Node { object, children, only })
        }
        _ => Block::Other,
    })
}

fn tri_shape(reader: &mut Reader, strings: &[String]) -> Result<Block> {
    let object = object(reader, strings)?;
    reader.skip(16 + 4)?;
    let (shader, alpha) = (reader.i32()?, reader.i32()?);
    let description = reader.u64()?;
    let triangle_count = reader.u16()? as usize;
    let vertex_count = reader.u16()? as usize;
    let data_size = reader.u32()? as usize;

    let mut mesh = Mesh::default();
    if data_size > 0 {
        let stride = (description & 0xF) as usize * 4;
        let offset = |shift: u32| ((description >> shift) & 0xF) as usize * 4;
        let attributes = (description >> 44) as u16;
        if stride == 0 {
            return Err(Error::new("vertices of no size"));
        }
        let vertices = reader.take(stride * vertex_count)?;
        for vertex in vertices.chunks_exact(stride) {
            let at = |offset: usize, size: usize| -> Result<Reader> {
                vertex
                    .get(offset..offset + size)
                    .map(Reader::new)
                    .ok_or_else(|| Error::new("a vertex attribute lies past the end of its vertex"))
            };
            if attributes & HAS_POSITION != 0 {
                mesh.positions.push(at(0, 12)?.vec3()?);
            }
            if attributes & HAS_UV != 0 {
                let mut uv = at(offset(8), 4)?;
                mesh.uvs.push([half(uv.u16()?), half(uv.u16()?)]);
            }
            if attributes & HAS_NORMAL != 0 {
                let normal = at(offset(16), 3)?.array::<3>()?;
                mesh.normals.push(normal.map(|b| f32::from(b) / 255.0 * 2.0 - 1.0));
            }
            if attributes & HAS_COLOR != 0 {
                let color = at(offset(24), 4)?.array::<4>()?;
                mesh.colors.push(color.map(|b| f32::from(b) / 255.0));
            }
        }
        for _ in 0..triangle_count {
            mesh.triangles.push([reader.u16()? as u32, reader.u16()? as u32, reader.u16()? as u32]);
        }
    }
    Ok(Block::Geometry(Geometry { object, mesh: MeshSource::Inline(mesh), shader, alpha }))
}

fn geometry_data(reader: &mut Reader, strips: bool) -> Result<Mesh> {
    let mut mesh = Mesh::default();
    reader.skip(4)?;
    let count = reader.u16()? as usize;
    reader.skip(2)?;
    if reader.u8()? != 0 {
        for _ in 0..count {
            mesh.positions.push(reader.vec3()?);
        }
    }
    let flags = reader.u16()?;
    reader.skip(4)?;
    let has_normals = reader.u8()? != 0;
    if has_normals {
        for _ in 0..count {
            mesh.normals.push(reader.vec3()?);
        }
        if flags & HAS_TANGENTS != 0 {
            reader.skip(count * 24)?;
        }
    }
    reader.skip(16)?;
    if reader.u8()? != 0 {
        for _ in 0..count {
            mesh.colors.push([reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?]);
        }
    }
    if flags & 1 != 0 {
        for _ in 0..count {
            mesh.uvs.push([reader.f32()?, reader.f32()?]);
        }
    }
    reader.skip(2 + 4)?;
    let triangle_count = reader.u16()? as usize;
    if strips {
        let strip_count = reader.u16()? as usize;
        let mut lengths = Vec::with_capacity(strip_count);
        for _ in 0..strip_count {
            lengths.push(reader.u16()? as usize);
        }
        if reader.u8()? != 0 {
            for length in lengths {
                let mut strip = Vec::with_capacity(length);
                for _ in 0..length {
                    strip.push(u32::from(reader.u16()?));
                }
                // Every other triangle of a strip is wound the other way; turn it back.
                for (index, window) in strip.windows(3).enumerate() {
                    let triangle = if index % 2 == 0 { [window[0], window[1], window[2]] } else { [window[0], window[2], window[1]] };
                    if triangle[0] != triangle[1] && triangle[1] != triangle[2] && triangle[0] != triangle[2] {
                        mesh.triangles.push(triangle);
                    }
                }
            }
        }
    } else {
        reader.skip(4)?;
        if reader.u8()? != 0 {
            for _ in 0..triangle_count {
                mesh.triangles.push([reader.u16()? as u32, reader.u16()? as u32, reader.u16()? as u32]);
            }
        }
    }
    Ok(mesh)
}

/// A 16-bit floating-point number.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1F);
    let fraction = f32::from(bits & 0x3FF);
    sign * match exponent {
        0 => fraction * 2f32.powi(-24),
        31 => {
            if fraction == 0.0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => (1.0 + fraction / 1024.0) * 2f32.powi(exponent - 15),
    }
}

#[cfg(test)]
#[path = "tests/nif.rs"]
mod tests;
