//! Writers of made-up Morrowind files for tests: plugins, textures, models and archives written to
//! a folder of their own, so that the tests need neither the game nor the mods.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use upstream::esp::{
    Cell, CellFlags, Header, Landscape, LandscapeFlags, LandscapeTexture, Plugin, Reference, TES3Object, TravelDestination,
};
use upstream::nif::glam::{Vec2, Vec3};
use upstream::nif::{
    NiAVObject, NiAlphaProperty, NiLODNode, NiNode, NiObject, NiSourceTexture, NiStream, NiTexturingProperty, NiTriShape,
    NiTriShapeData, RootCollisionNode, TextureMap, TextureSource,
};

/// A folder of its own under the system's temporary one, removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("esmap-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn join(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.0.join(relative)
    }

    /// Writes a text file, making the folders on the way.
    pub fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Default for TempDir {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Saves a plugin with these masters and records into `dir`, and returns its path.
pub fn save_plugin(dir: &Path, name: &str, masters: &[&str], objects: Vec<TES3Object>) -> PathBuf {
    let mut plugin = Plugin::new();
    plugin.objects.push(Header { masters: masters.iter().map(|master| (master.to_string(), 0)).collect(), ..Header::default() }.into());
    plugin.objects.extend(objects);
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    plugin.save_path(&path).unwrap();
    path
}

/// Flat land at `height` game units, with the texture numbers of each of its 16 x 16 squares
/// given row by row from the south (0 is the default texture).
pub fn land(grid: (i32, i32), height: f32, textures: Option<[[u16; 16]; 16]>, color: Option<[u8; 3]>) -> TES3Object {
    let mut land = Landscape { grid, landscape_flags: LandscapeFlags::USES_VERTEX_HEIGHTS_AND_NORMALS, ..Landscape::default() };
    land.vertex_heights.offset = height / 8.0;
    // Every normal points straight up.
    land.vertex_normals.data.iter_mut().flatten().for_each(|normal| *normal = [0, 0, 127]);
    if let Some(textures) = textures {
        land.landscape_flags |= LandscapeFlags::USES_TEXTURES;
        // The record keeps the squares in 4 x 4 blocks of 4 x 4.
        let raw = land.texture_indices.data.as_flattened_mut();
        let mut next = 0;
        for block_y in 0..4 {
            for block_x in 0..4 {
                for y in 0..4 {
                    for x in 0..4 {
                        raw[next] = textures[block_y * 4 + y][block_x * 4 + x];
                        next += 1;
                    }
                }
            }
        }
    }
    if let Some(color) = color {
        land.landscape_flags |= LandscapeFlags::USES_VERTEX_COLORS;
        land.vertex_colors.data.iter_mut().flatten().for_each(|vertex| *vertex = color);
    }
    land.into()
}

pub fn landscape_texture(index: u32, file_name: &str) -> TES3Object {
    LandscapeTexture { id: format!("tex{index}"), index, file_name: file_name.into(), ..LandscapeTexture::default() }.into()
}

/// An exterior Cell, with references numbered from one in the plugin itself.
pub fn exterior(grid: (i32, i32), name: &str, region: Option<&str>, references: Vec<Reference>) -> TES3Object {
    let mut cell = Cell { name: name.into(), region: region.map(Into::into), ..Cell::default() };
    cell.data.grid = grid;
    for reference in references {
        cell.references.insert((reference.mast_index, reference.refr_index), reference);
    }
    cell.into()
}

pub fn interior(name: &str, references: Vec<Reference>) -> TES3Object {
    let mut cell = Cell { name: name.into(), ..Cell::default() };
    cell.data.flags = CellFlags::IS_INTERIOR;
    for reference in references {
        cell.references.insert((reference.mast_index, reference.refr_index), reference);
    }
    cell.into()
}

/// A reference placed by the plugin (`master` 0) or by its `master`-th master.
pub fn placed(master: u32, index: u32, id: &str, x: f32, y: f32) -> Reference {
    Reference { mast_index: master, refr_index: index, id: id.into(), translation: [x, y, 0.0], ..Reference::default() }
}

/// A door leading to `cell` (empty for the exterior) at `to`.
pub fn door(master: u32, index: u32, x: f32, y: f32, cell: &str, to: [f32; 3]) -> Reference {
    Reference {
        destination: Some(TravelDestination { translation: to, cell: cell.into(), ..TravelDestination::default() }),
        ..placed(master, index, "door", x, y)
    }
}

pub fn deleted(master: u32, index: u32) -> Reference {
    Reference { mast_index: master, refr_index: index, deleted: Some(true), ..Reference::default() }
}

/// A one-colour PNG, under whatever name the game would look for.
pub fn texture(dir: &Path, relative: &str, rgba: [u8; 4], side: u32) -> PathBuf {
    let path = dir.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let image = image::RgbaImage::from_pixel(side, side, image::Rgba(rgba));
    let mut bytes = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    fs::write(&path, bytes).unwrap();
    path
}

/// A model: a flat square `half` units from its middle to each side, `height` units up, facing
/// up, with an optional texture and alpha. Next to it the model holds what the Map leaves out:
/// a collision shape, an editor marker, and the far versions of a node with levels of detail.
pub fn square_model(texture: Option<&str>, cutout: bool, half: f32, height: f32) -> Vec<u8> {
    let mut stream = NiStream::new();
    let square = |stream: &mut NiStream, name: &str, z: f32| {
        let mut data = NiTriShapeData::default();
        let geometry = &mut data.base.base;
        geometry.vertices = vec![Vec3::new(-half, -half, z), Vec3::new(half, -half, z), Vec3::new(half, half, z), Vec3::new(-half, half, z)];
        geometry.normals = vec![Vec3::Z; 4];
        geometry.uv_sets = vec![Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)];
        data.triangles = vec![[0, 1, 2], [0, 2, 3]];
        let data = stream.insert(data);
        let mut shape = NiTriShape::default();
        shape.base.base.geometry_data = data.cast();
        shape.base.base.base.base.name = name.into();
        shape
    };

    // The look of the model: its texture and whether transparent parts are holes.
    let mut properties = Vec::new();
    if let Some(file) = texture {
        let source = stream.insert(NiSourceTexture { source: TextureSource::External(file.into()), ..NiSourceTexture::default() });
        let map = upstream::nif::Map { texture: source, ..Default::default() };
        let texturing = stream.insert(NiTexturingProperty { texture_maps: vec![Some(TextureMap::Map(map))], ..NiTexturingProperty::default() });
        properties.push(texturing.cast());
    }
    if cutout {
        let mut alpha = NiAlphaProperty::default();
        alpha.base.flags = 0x0200;
        properties.push(stream.insert(alpha).cast());
    }
    let mut shape = square(&mut stream, "square", height);
    shape.base.base.base.properties = properties.clone();
    let shape = stream.insert(shape);

    // Left out of the picture: a far, higher version of the square, a marker and a collision shape.
    let far = square(&mut stream, "far", height + 1000.0);
    let far = stream.insert(far);
    let mut near_again = square(&mut stream, "near", height);
    near_again.base.base.base.properties = properties;
    let near_again = stream.insert(near_again);
    let mut lod = NiLODNode::default();
    lod.base.children = vec![near_again.cast(), far.cast()];
    let lod = stream.insert(lod);
    let marker = square(&mut stream, "EditorMarker", height + 2000.0);
    let marker = stream.insert(marker);
    let mut collision = RootCollisionNode::default();
    let solid = square(&mut stream, "collision", height + 3000.0);
    collision.base.children = vec![stream.insert(solid).cast()];
    let collision = stream.insert(collision);

    let root = NiNode { children: vec![shape.cast::<NiAVObject>(), lod.cast(), marker.cast(), collision.cast()], ..Default::default() };
    let root = stream.insert(root);
    stream.roots = vec![root.cast::<NiObject>()];
    stream.save_bytes().unwrap()
}

/// A BSA archive holding the given files.
pub fn archive(path: &Path, files: &[(&str, Vec<u8>)]) {
    let mut builder = upstream::bsa::Builder::new();
    for (name, bytes) in files {
        builder.insert(name.to_string(), bytes.clone()).unwrap();
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    builder.save_path(path).unwrap();
}
