//! Skyrim's Terrain: the landscape and the objects of one World with its Overlay Worlds, read
//! through the `tes5` crate (ADR 0005).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context, Result};
use image::imageops::FilterType;
use image::RgbaImage;
use rayon::prelude::*;
use tes3::land::Grid;
use tes3::models;
use tes3::nif::glam::Vec3;
use tes5::bsa::Archive;
use encoding_rs::{Encoding, WINDOWS_1251, WINDOWS_1252};
use tes5::plugin::{FormId, Header, Plugin, Tag, Text, DELETED};
use tes5::records::{self, cell_grid, QUARTER_VERTS, VERTS};
use tes5::strings::{self, Strings};

mod icons;
mod locations;

use crate::config::{find_file, LocalPaths, PluginSet, SetsFile};
use crate::objects::{Objects, Placement};
use crate::render::{shade, Ground, Surface};
use crate::{bounds_of, manifest_set, render_terrain, write_locations, write_manifest, Manifest, ManifestSet, ManifestWorld};

/// Side of a Cell in game units.
pub const CELL_SIZE: f32 = records::CELL_SIZE;
/// How many times a landscape texture repeats along the side of a quarter of a Cell.
const TEXTURE_REPEATS: f32 = 6.0;
/// The texture of a quarter whose landscape names none.
const DEFAULT_TEXTURE: &str = "landscape\\dirt02.dds";
/// Record flag of a reference that the game shows only once a quest enables it.
const INITIALLY_DISABLED: u32 = 0x800;
/// A water height of a Cell beyond this is a placeholder for "the World's own".
const NO_WATER_HEIGHT: f32 = 1.0e6;

/// The keyword of the location records that are Holds.
const HOLD_KEYWORD: &str = "LocTypeHold";

/// Records of the kinds that can be placed in a World and have a model of their own.
const PLACEABLE: [Tag; 10] = [*b"STAT", *b"MSTT", *b"TREE", *b"FLOR", *b"FURN", *b"DOOR", *b"ACTI", *b"CONT", *b"LIGH", *b"SCOL"];

/// Reads files the way the game does: loose files first, then archives, later ones first.
pub struct Assets {
    dirs: Vec<PathBuf>,
    archives: Vec<Archive>,
}

impl Assets {
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self { dirs, archives: Vec::new() }
    }

    pub fn add_archive(&mut self, path: &Path) -> Result<()> {
        let archive = Archive::open(path).map_err(|error| anyhow!("opening {}: {error}", path.display()))?;
        self.archives.push(archive);
        Ok(())
    }

    /// A file by its path inside the data folder, such as `meshes\x\y.nif`, in any case.
    pub fn read(&self, relative: &str) -> Option<Vec<u8>> {
        let relative = relative.replace('/', "\\").to_ascii_lowercase();
        for dir in &self.dirs {
            // Joined part by part: a backslash separates nothing outside Windows.
            let path = relative.split('\\').fold(dir.clone(), |path, part| path.join(part));
            if let Ok(bytes) = fs::read(path) {
                return Some(bytes);
            }
        }
        self.archives.iter().rev().find_map(|archive| archive.read(&relative).ok().flatten())
    }

    /// A texture by the name a record or a model gives it, with or without `textures\`.
    pub fn texture(&self, name: &str) -> Option<RgbaImage> {
        let name = name.replace('/', "\\").to_ascii_lowercase();
        let name = name.strip_prefix("textures\\").unwrap_or(&name);
        let image = tes5::dds::decode(&self.read(&format!("textures\\{name}"))?).ok()?;
        RgbaImage::from_raw(image.width, image.height, image.pixels)
    }

    /// The surfaces of a model by its path under `meshes\`, as the renderer takes them. Effects,
    /// such as glows and mist, and surfaces without a texture are left out.
    pub fn model(&self, mesh: &str) -> Option<Vec<models::Shape>> {
        let nif = tes5::nif::Nif::from_bytes(&self.read(&format!("meshes\\{mesh}"))?).ok()?;
        let shapes = nif
            .shapes()
            .into_iter()
            .filter(|shape| !shape.effect && shape.texture.is_some() && !faded_out(&shape.colors))
            .map(|shape| models::Shape {
                positions: shape.positions.into_iter().map(Vec3::from).collect(),
                normals: shape.normals.into_iter().map(Vec3::from).collect(),
                uvs: shape.uvs,
                colors: shape.colors.into_iter().map(|[r, g, b, _]| [r, g, b]).collect(),
                triangles: shape.triangles,
                texture: shape.texture.map(|name| name.replace('/', "\\").to_ascii_lowercase()),
                cutout: shape.cutout.is_some(),
            })
            .collect();
        Some(shapes)
    }
}

/// Whether the vertex colours of a surface make all of it transparent. Rocks and mountains carry
/// such skirts of snow or dirt: the game only uses them to blend into the landscape around.
fn faded_out(colors: &[[f32; 4]]) -> bool {
    !colors.is_empty() && colors.iter().all(|color| color[3] < 0.05)
}

/// A landscape texture shrunk to the size it is drawn at.
struct Texture {
    side: usize,
    pixels: Vec<[f32; 3]>,
}

/// The textures of a quarter of a Cell, as indices into `Land::textures`.
#[derive(Debug, Clone, PartialEq)]
struct Quarter {
    base: u16,
    /// Textures laid over the base, lowest first, with how much of each shows at each sample.
    layers: Vec<(u16, Box<[[u8; QUARTER_VERTS]; QUARTER_VERTS]>)>,
}

struct Cell {
    heights: Box<[[f32; VERTS]; VERTS]>,
    normals: Option<Box<[[[i8; 3]; VERTS]; VERTS]>>,
    colors: Option<Box<[[[u8; 3]; VERTS]; VERTS]>>,
    /// South-west, south-east, north-west, north-east.
    quarters: [Quarter; 4],
}

/// The landscape of a World, with that of its Overlay Worlds where they have their own.
pub struct Land {
    cells: HashMap<Grid, Cell>,
    textures: Vec<Texture>,
    /// Height of the water surface by Cell; the World's own where a Cell does not set it.
    water: HashMap<Grid, f32>,
    world_water: Option<f32>,
    pub missing_textures: Vec<String>,
}

impl Land {
    /// Leaves out the landscape and water of the Cells outside `bounds`: west, south, east, north;
    /// and every land mass within them that reaches their edge, as a far coast does.
    pub fn keep_within(&mut self, bounds: [i32; 4]) {
        let within = |grid: &Grid| (bounds[0]..=bounds[2]).contains(&grid.0) && (bounds[1]..=bounds[3]).contains(&grid.1);
        self.cells.retain(|grid, _| within(grid));
        self.water.retain(|grid, _| within(grid));
        let on_edge = |grid: &Grid| grid.0 == bounds[0] || grid.0 == bounds[2] || grid.1 == bounds[1] || grid.1 == bounds[3];
        // The dry Cells that touch the edge, and every dry Cell joined to them, corners included.
        let dry: HashSet<Grid> = self.dry_cells().into_iter().collect();
        let mut far: HashSet<Grid> = dry.iter().copied().filter(on_edge).collect();
        let mut queue: Vec<Grid> = far.iter().copied().collect();
        while let Some((x, y)) = queue.pop() {
            for next in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy))) {
                if dry.contains(&next) && far.insert(next) {
                    queue.push(next);
                }
            }
        }
        // The shallows along it go too: their sea floor would show the coast's outline.
        let around = |&(x, y): &Grid| (-1..=1).any(|dx| (-1..=1).any(|dy| far.contains(&(x + dx, y + dy))));
        self.cells.retain(|grid, _| !around(grid));
        self.water.retain(|grid, _| !around(grid));
    }

    /// The Cells with landscape.
    pub fn cells(&self) -> Vec<Grid> {
        let mut cells: Vec<Grid> = self.cells.keys().copied().collect();
        cells.sort_unstable();
        cells
    }

    /// The Cells where some land rises above the water.
    pub fn dry_cells(&self) -> Vec<Grid> {
        let mut cells: Vec<Grid> = self
            .cells
            .iter()
            .filter(|(grid, cell)| {
                let water = self.water.get(grid).copied().or(self.world_water).unwrap_or(f32::MIN);
                cell.heights.iter().flatten().any(|&height| height > water)
            })
            .map(|(grid, _)| *grid)
            .collect();
        cells.sort_unstable();
        cells
    }
}

impl Ground for Land {
    fn paint(&self, grid: Grid, n: usize) -> (Vec<[f32; 3]>, Vec<f32>) {
        let cell = &self.cells[&grid];
        let mut land = vec![[0.0f32; 3]; n * n];
        let mut heights = vec![0.0f32; n * n];
        let sample = |texture: u16, u: f32, v: f32| {
            let texture = &self.textures[texture as usize];
            // Image rows run from the top, southwards.
            let column = ((u * 2.0 * TEXTURE_REPEATS).fract() * texture.side as f32) as usize;
            let row = ((1.0 - (v * 2.0 * TEXTURE_REPEATS).fract()) * texture.side as f32) as usize;
            texture.pixels[row.min(texture.side - 1) * texture.side + column.min(texture.side - 1)]
        };
        for py in 0..n {
            for px in 0..n {
                let u = (px as f32 + 0.5) / n as f32;
                let v = 1.0 - (py as f32 + 0.5) / n as f32;
                let (east, north) = (usize::from(u >= 0.5), usize::from(v >= 0.5));
                let quarter = &cell.quarters[north * 2 + east];
                let mut color = sample(quarter.base, u, v);
                if !quarter.layers.is_empty() {
                    let within = Surface::at(QUARTER_VERTS, u * 2.0 - east as f32, v * 2.0 - north as f32);
                    for (texture, opacity) in &quarter.layers {
                        let alpha = within.lerp(|j, i| f32::from(opacity[j][i])) / 255.0;
                        if alpha > 0.0 {
                            let over = sample(*texture, u, v);
                            for c in 0..3 {
                                color[c] += (over[c] - color[c]) * alpha;
                            }
                        }
                    }
                }

                let surface = Surface::at(VERTS, u, v);
                if let Some(colors) = &cell.colors {
                    for c in 0..3 {
                        color[c] *= surface.lerp(|j, i| f32::from(colors[j][i][c])) / 255.0;
                    }
                }
                let light = match &cell.normals {
                    Some(normals) => shade([0, 1, 2].map(|c| surface.lerp(|j, i| f32::from(normals[j][i][c])))),
                    None => 1.0,
                };
                let at = py * n + px;
                for c in 0..3 {
                    land[at][c] = (color[c] * light).min(255.0);
                }
                heights[at] = surface.lerp(|j, i| cell.heights[j][i]);
            }
        }
        (land, heights)
    }

    fn water_level(&self, grid: Grid) -> Option<f32> {
        self.water.get(&grid).copied().or(self.world_water)
    }
}

/// What the plugins of a set say about the World the Map shows.
pub struct Loaded {
    /// The name of the World as the game shows it, where it has one.
    pub name: Option<Names>,
    pub land: Land,
    pub placements: Vec<Placement>,
    /// The named map markers of the World and its Overlay Worlds, in no set order.
    pub markers: Vec<Marker>,
    /// The doors of the World and its Overlay Worlds into interiors and other Worlds.
    pub doors: Vec<Door>,
    /// The Holds, with the places in the World known to lie in each.
    pub holds: Vec<Hold>,
    /// The areas of the World's regions by their editor IDs in lower case: polygons in Cells.
    pub areas: HashMap<String, Polygons>,
    /// The bounds of the Cells of the World with a navmesh, where a player can walk: west,
    /// south, east, north. None for a World without navmeshes.
    pub navmesh_bounds: Option<[i32; 4]>,
}

/// The area of a region: polygons with their points in Cells.
pub type Polygons = Vec<Vec<[f32; 2]>>;

/// A Hold: a location record with the `LocTypeHold` keyword.
#[derive(Debug, Clone, PartialEq)]
pub struct Hold {
    pub editor_id: String,
    pub names: Names,
    /// Places in the World and its Overlay Worlds that belong to the Hold, in Cells: the middle
    /// of each Cell that names one of its locations, and the centre marker of each of them.
    pub seeds: Vec<[f32; 2]>,
}

/// What the Map needs of a location record (LCTN).
struct GameLocation {
    editor_id: String,
    names: Option<Names>,
    parent: Option<GlobalId>,
    /// The reference that marks its centre.
    centre: Option<GlobalId>,
    keywords: Vec<GlobalId>,
}

/// A name as players see it: in English and, where the game has one, in Russian.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Names {
    pub en: String,
    pub ru: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub names: Names,
    /// The marker type, which picks its icon.
    pub kind: u16,
    pub position: [f32; 3],
}

/// A door that leads out of the World the Map shows, named after where it leads.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub names: Names,
    pub position: [f32; 3],
    /// For a door into another World: that World's editor ID in lower case, and where in it the
    /// door brings the player, in game units.
    pub to: Option<(String, [f32; 3])>,
}

/// Where a door stands: in a World, or in an interior Cell, by global ID.
#[derive(Clone, Copy)]
enum DoorPlace {
    World(GlobalId),
    Interior(GlobalId),
}

/// The strings files of a localized plugin, where the game has them.
#[derive(Default)]
struct PluginStrings {
    english: Option<Strings>,
    russian: Option<Strings>,
}

impl PluginStrings {
    fn load(plugin: &str, assets: &Assets) -> Self {
        let read = |language: &str| {
            let bytes = assets.read(&strings::file_name(plugin, language, "strings"))?;
            Strings::from_bytes(&bytes, strings::Kind::Plain).ok()
        };
        Self { english: read("english"), russian: read("russian") }
    }

    /// The names a text shows. A name only the Russian strings have is its English name too.
    fn names(&self, text: Text) -> Option<Names> {
        let (en, ru) = match text {
            Text::Inline(bytes) => (Some(decode(bytes, WINDOWS_1252)), None),
            Text::Id(id) => (
                self.english.as_ref().and_then(|strings| strings.get(id)).map(|bytes| decode(bytes, WINDOWS_1252)),
                self.russian.as_ref().and_then(|strings| strings.get(id)).map(|bytes| decode(bytes, WINDOWS_1251)),
            ),
        };
        let ru = ru.filter(|ru| !ru.is_empty());
        let en = en.filter(|en| !en.is_empty()).or_else(|| ru.clone())?;
        let ru = ru.filter(|ru| *ru != en);
        Some(Names { en, ru })
    }
}

/// Text of the strings files or of a plugin: UTF-8 in Skyrim Special Edition, the Windows code
/// page of its language in older files.
fn decode(bytes: &[u8], legacy: &'static Encoding) -> String {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => legacy.decode_without_bom_handling(bytes).0.into_owned(),
    };
    text.trim().to_string()
}

/// A record's ID in one numbering across the whole load order: the load order position of the
/// plugin that defined it, then its number there.
type GlobalId = u32;

/// A Cell of a wanted World, by its global ID.
#[derive(Clone, Copy)]
struct CellInfo {
    grid: Grid,
    overlay: bool,
    /// The location record the Cell names.
    location: Option<GlobalId>,
}

/// Collects the records of the plugins, later plugins overriding earlier ones.
#[derive(Default)]
struct Reader {
    /// Lower-case file names of the plugins read so far, in load order.
    files: Vec<String>,
    /// Wanted Worlds by global ID: whether each is an Overlay World.
    worlds: HashMap<GlobalId, bool>,
    world_water: Option<f32>,
    cells: HashMap<GlobalId, CellInfo>,
    water: HashMap<Grid, f32>,
    main_land: HashMap<Grid, records::Land>,
    overlay_land: HashMap<Grid, records::Land>,
    /// Landscape texture to its texture set.
    landscape_textures: HashMap<GlobalId, GlobalId>,
    /// Texture set to its colour texture.
    texture_sets: HashMap<GlobalId, String>,
    /// Placeable record to its model under `meshes\`, in lower case.
    models: HashMap<GlobalId, String>,
    references: HashMap<GlobalId, (GlobalId, records::Reference)>,
    /// Names of every World.
    world_names: HashMap<GlobalId, Names>,
    /// Editor IDs of every World, in lower case.
    world_editor_ids: HashMap<GlobalId, String>,
    /// Names of the interior Cells.
    interiors: HashMap<GlobalId, Names>,
    /// Where each door that leads somewhere stands, in any World or interior.
    door_places: HashMap<GlobalId, DoorPlace>,
    /// The doors of the wanted Worlds: where each stands, the door on its other side and where
    /// that door brings the player.
    teleports: HashMap<GlobalId, ([f32; 3], GlobalId, [f32; 3])>,
    markers: HashMap<GlobalId, Marker>,
    /// The references and actors that a quest enables later, anywhere.
    disabled: HashSet<GlobalId>,
    /// The references and actors that are enabled with another, anywhere: the other, and
    /// whether they are enabled when it is disabled.
    parents: HashMap<GlobalId, (GlobalId, bool)>,
    /// The keywords that mark a location record as a Hold.
    hold_keywords: HashSet<GlobalId>,
    locations: HashMap<GlobalId, GameLocation>,
    /// The areas of every region by its editor ID in lower case: its World and its polygons.
    areas: HashMap<String, (GlobalId, Polygons)>,
    /// The Cells of the wanted World, not its Overlay Worlds, that have a navmesh.
    navmeshes: HashSet<Grid>,
}

impl Reader {
    /// The global ID of `id` as written in the plugin at `own` in the load order.
    fn global(&self, header: &Header, own: usize, id: FormId) -> Option<GlobalId> {
        let owner = match header.masters.get(id.file()) {
            Some(master) => self.files.iter().position(|file| file.eq_ignore_ascii_case(master))?,
            None => own,
        };
        Some(((owner as u32) << 24) | id.object())
    }

    fn read_plugin(&mut self, path: &Path, world: &str, overlay: &[String], assets: &Assets) -> Result<()> {
        let plugin = Plugin::from_path(path).map_err(|error| anyhow!("{error}"))?;
        let own = self.files.len();
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_ascii_lowercase();
        let header = &plugin.header;
        let localized = header.is_localized();
        // A localized plugin keeps the names it gives in strings files of its own.
        let strings = if localized { PluginStrings::load(&name, assets) } else { PluginStrings::default() };
        self.files.push(name);
        let mut kinds: Vec<Tag> = vec![*b"WRLD", *b"CELL", *b"LTEX", *b"TXST", *b"KYWD", *b"LCTN", *b"REGN", *b"NAVM"];
        kinds.extend(PLACEABLE);
        for located in plugin.records_of(&kinds) {
            let located = located.map_err(|error| anyhow!("{}: {error}", path.display()))?;
            let record = &located.record;
            let Some(id) = self.global(header, own, record.id) else { continue };
            if &record.kind == b"NAVM" {
                // Only where a navmesh is matters, not its shape, so it is never unpacked.
                let cell = located.cell.and_then(|cell| self.global(header, own, cell)).and_then(|cell| self.cells.get(&cell));
                if let Some(&CellInfo { grid, overlay: false, .. }) = cell {
                    if record.flags & DELETED == 0 {
                        self.navmeshes.insert(grid);
                    }
                }
                continue;
            }
            let fields = record.fields().map_err(|error| anyhow!("{}: {error}", path.display()))?;
            // The World and the Cell the record is in, if they are wanted.
            let in_world = located.world.and_then(|world| self.global(header, own, world)).and_then(|world| self.worlds.get(&world).copied());
            if matches!(&record.kind, b"REFR" | b"ACHR") {
                if record.flags & (DELETED | INITIALLY_DISABLED) != 0 {
                    self.disabled.insert(id);
                } else {
                    self.disabled.remove(&id);
                }
                // Any reference can be an enable parent, wherever it stands.
                let parent = fields.get(b"XESP").filter(|data| data.len() >= 4).and_then(|data| {
                    let parent = self.global(header, own, FormId(u32::from_le_bytes(data[..4].try_into().unwrap())))?;
                    Some((parent, data.get(4).is_some_and(|flags| flags & 1 != 0)))
                });
                match parent {
                    Some(parent) => self.parents.insert(id, parent),
                    None => self.parents.remove(&id),
                };
            }
            match &record.kind {
                b"WRLD" => {
                    match fields.text(b"FULL", localized).and_then(|text| strings.names(text)) {
                        Some(names) => self.world_names.insert(id, names),
                        None => self.world_names.remove(&id),
                    };
                    let editor_id = fields.editor_id().unwrap_or_default();
                    self.world_editor_ids.insert(id, editor_id.to_ascii_lowercase());
                    let main = editor_id.eq_ignore_ascii_case(world);
                    if main || overlay.iter().any(|name| name.eq_ignore_ascii_case(&editor_id)) {
                        self.worlds.insert(id, !main);
                    }
                    if main {
                        if let Some(water) = fields.get(b"DNAM").and_then(|data| data.get(4..8)) {
                            self.world_water = Some(f32::from_le_bytes(water.try_into().unwrap()));
                        }
                    }
                }
                b"CELL" => {
                    if located.world.is_none() {
                        match fields.text(b"FULL", localized).and_then(|text| strings.names(text)) {
                            Some(names) if record.flags & DELETED == 0 => self.interiors.insert(id, names),
                            _ => self.interiors.remove(&id),
                        };
                        continue;
                    }
                    let Some(overlay) = in_world else { continue };
                    let Some(grid) = cell_grid(&fields) else { continue };
                    let location = fields.form_id(b"XLCN").and_then(|location| self.global(header, own, location));
                    self.cells.insert(id, CellInfo { grid, overlay, location });
                    let height = fields.get(b"XCLW").and_then(|data| data.get(..4)).map(|data| f32::from_le_bytes(data.try_into().unwrap()));
                    match height {
                        Some(height) if !overlay && height.abs() < NO_WATER_HEIGHT => {
                            self.water.insert(grid, height);
                        }
                        _ => {}
                    }
                }
                b"LAND" => {
                    let Some(cell) = located.cell.and_then(|cell| self.global(header, own, cell)) else { continue };
                    let Some(&CellInfo { grid, overlay, .. }) = self.cells.get(&cell) else { continue };
                    let land = if record.flags & DELETED != 0 {
                        None
                    } else {
                        let mut land = records::Land::decode(&fields).map_err(|error| anyhow!("{}: LAND {:08X}: {error}", path.display(), record.id.0))?;
                        // Texture IDs become global ones here, while the plugin's masters are known.
                        for quarter in &mut land.quarters {
                            quarter.base = quarter.base.and_then(|texture| self.global(header, own, texture)).map(FormId);
                            for layer in &mut quarter.layers {
                                layer.texture = FormId(self.global(header, own, layer.texture).unwrap_or(0));
                            }
                        }
                        land.heights.is_some().then_some(land)
                    };
                    let lands = if overlay { &mut self.overlay_land } else { &mut self.main_land };
                    match land {
                        Some(land) => lands.insert(grid, land),
                        None => lands.remove(&grid),
                    };
                }
                b"LTEX" => {
                    if let Some(set) = fields.form_id(b"TNAM").and_then(|set| self.global(header, own, set)) {
                        self.landscape_textures.insert(id, set);
                    }
                }
                b"TXST" => {
                    if let Some(color) = records::texture_set(&fields).into_iter().next().filter(|name| !name.is_empty()) {
                        self.texture_sets.insert(id, color);
                    }
                }
                b"REFR" => {
                    // Doors anywhere: where the doors of the wanted Worlds lead.
                    if fields.get(b"XTEL").is_some() {
                        let place = match located.world.and_then(|world| self.global(header, own, world)) {
                            Some(world) => Some(DoorPlace::World(world)),
                            None => located.cell.and_then(|cell| self.global(header, own, cell)).map(DoorPlace::Interior),
                        };
                        match place {
                            Some(place) if record.flags & DELETED == 0 => self.door_places.insert(id, place),
                            _ => self.door_places.remove(&id),
                        };
                    }
                    if in_world.is_none() {
                        continue;
                    }
                    // What a quest enables later is not there when the game starts.
                    if record.flags & (DELETED | INITIALLY_DISABLED) != 0 {
                        self.references.remove(&id);
                        self.markers.remove(&id);
                        self.teleports.remove(&id);
                        continue;
                    }
                    let reference = records::Reference::decode(&fields, localized).map_err(|error| anyhow!("{}: REFR {:08X}: {error}", path.display(), record.id.0))?;
                    let marker = reference.marker.as_ref().and_then(|marker| {
                        let text = match marker.name.as_ref()? {
                            records::Name::Inline(bytes) => Text::Inline(bytes),
                            records::Name::Id(id) => Text::Id(*id),
                        };
                        Some(Marker { names: strings.names(text)?, kind: marker.kind, position: reference.position })
                    });
                    match marker {
                        Some(marker) => self.markers.insert(id, marker),
                        None => self.markers.remove(&id),
                    };
                    match reference.teleport.as_ref().and_then(|teleport| Some((self.global(header, own, teleport.door)?, teleport.position))) {
                        Some((door, arrival)) => self.teleports.insert(id, (reference.position, door, arrival)),
                        None => self.teleports.remove(&id),
                    };
                    let Some(base) = self.global(header, own, reference.base) else { continue };
                    self.references.insert(id, (base, reference));
                }
                b"REGN" => {
                    let name = fields.editor_id().unwrap_or_default().to_ascii_lowercase();
                    let world = fields.form_id(b"WNAM").and_then(|world| self.global(header, own, world));
                    match world {
                        Some(world) if record.flags & DELETED == 0 => {
                            let polygons = fields
                                .all(b"RPLD")
                                .map(|points| {
                                    points
                                        .as_chunks::<8>()
                                        .0
                                        .iter()
                                        .map(|point| {
                                            let [x, y] = [&point[..4], &point[4..]].map(|value| f32::from_le_bytes(value.try_into().unwrap()));
                                            [x / CELL_SIZE, y / CELL_SIZE]
                                        })
                                        .collect()
                                })
                                .collect();
                            self.areas.insert(name, (world, polygons));
                        }
                        _ => {
                            self.areas.remove(&name);
                        }
                    }
                }
                b"KYWD" => {
                    if fields.editor_id().is_some_and(|name| name.eq_ignore_ascii_case(HOLD_KEYWORD)) {
                        self.hold_keywords.insert(id);
                    }
                }
                b"LCTN" => {
                    if record.flags & DELETED != 0 {
                        self.locations.remove(&id);
                        continue;
                    }
                    let keywords = fields
                        .get(b"KWDA")
                        .unwrap_or_default()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter_map(|bytes| self.global(header, own, FormId(u32::from_le_bytes(*bytes))))
                        .collect();
                    let location = GameLocation {
                        editor_id: fields.editor_id().unwrap_or_default(),
                        names: fields.text(b"FULL", localized).and_then(|text| strings.names(text)),
                        parent: fields.form_id(b"PNAM").and_then(|parent| self.global(header, own, parent)),
                        centre: fields.form_id(b"MNAM").and_then(|centre| self.global(header, own, centre)),
                        keywords,
                    };
                    self.locations.insert(id, location);
                }
                kind if PLACEABLE.contains(kind) => match records::model(&fields) {
                    Some(model) => {
                        self.models.insert(id, model.replace('/', "\\").to_ascii_lowercase());
                    }
                    None => {
                        self.models.remove(&id);
                    }
                },
                _ => {}
            }
        }
        Ok(())
    }

    fn finish(self, assets: &Assets, texture_pixels: u32) -> Loaded {
        let name = self.worlds.iter().find(|(_, &overlay)| !overlay).and_then(|(id, _)| self.world_names.get(id)).cloned();
        let doors = self.doors();
        let holds = self.holds();
        // The regions come before the Worlds in a plugin, so which World is wanted is known only now.
        let main: HashSet<GlobalId> = self.worlds.iter().filter(|(_, &overlay)| !overlay).map(|(&id, _)| id).collect();
        let areas = self.areas.iter().filter(|(_, (world, _))| main.contains(world)).map(|(name, (_, polygons))| (name.clone(), polygons.clone())).collect();
        let markers = self.markers.iter().filter(|(id, _)| self.shown(**id)).map(|(_, marker)| marker.clone()).collect();
        let navmeshes: Vec<Grid> = self.navmeshes.iter().copied().collect();
        let navmesh_bounds = (!navmeshes.is_empty()).then(|| bounds_of(&navmeshes));
        let Reader { main_land, overlay_land, landscape_textures, texture_sets, models, references, water, world_water, .. } = self;
        // The colour texture of each landscape texture used, by its file.
        let mut names: Vec<String> = vec![DEFAULT_TEXTURE.to_string()];
        let mut index_of: HashMap<String, u16> = HashMap::from([(DEFAULT_TEXTURE.to_string(), 0)]);
        let mut texture = |id: Option<FormId>| -> u16 {
            let name = id
                .and_then(|id| landscape_textures.get(&id.0))
                .and_then(|set| texture_sets.get(set))
                .map(|name| name.to_ascii_lowercase());
            let Some(name) = name else { return 0 };
            *index_of.entry(name.clone()).or_insert_with(|| {
                names.push(name);
                (names.len() - 1) as u16
            })
        };

        let mut cells: HashMap<Grid, Cell> = HashMap::new();
        for (grid, land) in main_land.into_iter().chain(overlay_land) {
            let quarters = land.quarters.map(|quarter| Quarter {
                base: texture(quarter.base),
                layers: quarter
                    .layers
                    .into_iter()
                    .map(|layer| {
                        let opacity = Box::new(layer.opacity.map(|row| row.map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8)));
                        (texture(Some(layer.texture)), opacity)
                    })
                    .collect(),
            });
            let heights = land.heights.expect("only landscape with heights is kept");
            cells.insert(grid, Cell { heights, normals: land.normals, colors: land.colors, quarters });
        }

        let side = (texture_pixels as f32 / 2.0 / TEXTURE_REPEATS).ceil().max(1.0) as u32;
        let side = side.next_power_of_two();
        let loaded: Vec<Option<Texture>> = names
            .par_iter()
            .map(|name| {
                let image = assets.texture(name)?;
                let small = image::imageops::resize(&image, side, side, FilterType::Triangle);
                Some(Texture { side: side as usize, pixels: small.pixels().map(|p| [p[0], p[1], p[2]].map(f32::from)).collect() })
            })
            .collect();
        let mut missing_textures = Vec::new();
        let textures = names
            .iter()
            .zip(loaded)
            .map(|(name, texture)| {
                texture.unwrap_or_else(|| {
                    missing_textures.push(name.clone());
                    Texture { side: 1, pixels: vec![[128.0; 3]] }
                })
            })
            .collect();

        let mut placements: Vec<Placement> = references
            .into_values()
            .filter_map(|(base, reference)| {
                let mesh = models.get(&base)?;
                Some(Placement { mesh: mesh.clone(), position: reference.position, rotation: reference.rotation, scale: reference.scale })
            })
            .collect();
        // The order of a hash map changes from run to run; the tiles should not.
        placements.sort_by(|a, b| a.position.partial_cmp(&b.position).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.mesh.cmp(&b.mesh)));

        Loaded { name, land: Land { cells, textures, water, world_water, missing_textures }, placements, markers, doors, holds, areas, navmesh_bounds }
    }

    /// Whether a reference of the wanted Worlds is there when the game starts, as far as the
    /// reference it is enabled with says: it is when that one is, or when it is not if it says so.
    fn shown(&self, id: GlobalId) -> bool {
        match self.parents.get(&id) {
            Some(&(parent, opposite)) => self.enabled(parent, 0) != opposite,
            None => true,
        }
    }

    /// Whether a reference is there when the game starts. One with an enable parent follows its
    /// parent, whatever its own flag says.
    fn enabled(&self, id: GlobalId, depth: u32) -> bool {
        match self.parents.get(&id) {
            // Parents can loop in a broken plugin.
            Some(&(parent, opposite)) if depth < 32 => self.enabled(parent, depth + 1) != opposite,
            _ => !self.disabled.contains(&id),
        }
    }

    /// The Hold a location lies in, through its parents; itself if it is one.
    fn hold_of(&self, mut location: GlobalId) -> Option<GlobalId> {
        // Parents can loop in a broken plugin.
        for _ in 0..32 {
            let record = self.locations.get(&location)?;
            if record.keywords.iter().any(|keyword| self.hold_keywords.contains(keyword)) {
                return Some(location);
            }
            location = record.parent?;
        }
        None
    }

    /// The named Holds that have at least one place in the wanted Worlds, by editor ID.
    fn holds(&self) -> Vec<Hold> {
        let mut seeds: HashMap<GlobalId, Vec<[f32; 2]>> = HashMap::new();
        for cell in self.cells.values() {
            if let Some(hold) = cell.location.and_then(|location| self.hold_of(location)) {
                seeds.entry(hold).or_default().push([cell.grid.0 as f32 + 0.5, cell.grid.1 as f32 + 0.5]);
            }
        }
        for (&id, location) in &self.locations {
            let Some((_, centre)) = location.centre.and_then(|centre| self.references.get(&centre)) else { continue };
            if let Some(hold) = self.hold_of(id) {
                seeds.entry(hold).or_default().push([centre.position[0] / CELL_SIZE, centre.position[1] / CELL_SIZE]);
            }
        }
        let mut holds: Vec<Hold> = seeds
            .into_iter()
            .filter_map(|(id, mut seeds)| {
                let location = &self.locations[&id];
                seeds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                Some(Hold { editor_id: location.editor_id.clone(), names: location.names.clone()?, seeds })
            })
            .collect();
        holds.sort_by(|a, b| a.editor_id.cmp(&b.editor_id));
        holds
    }

    /// The doors of the wanted Worlds that lead into interiors or other Worlds, named after the
    /// place they lead to. Doors between the World and its Overlay Worlds, such as city gates,
    /// lead nowhere the Map does not show.
    fn doors(&self) -> Vec<Door> {
        self.teleports
            .iter()
            .filter(|(id, _)| self.shown(**id))
            .filter_map(|(_, &(position, other, arrival))| {
                let (names, to) = match *self.door_places.get(&other)? {
                    DoorPlace::Interior(cell) => (self.interiors.get(&cell)?, None),
                    DoorPlace::World(world) if self.worlds.contains_key(&world) => return None,
                    DoorPlace::World(world) => (self.world_names.get(&world)?, self.world_editor_ids.get(&world).map(|editor_id| (editor_id.clone(), arrival))),
                };
                Some(Door { names: names.clone(), position, to })
            })
            .collect()
    }
}

/// Reads the landscape and the placed objects of `world` and of its Overlay Worlds from the
/// plugins, in load order. Each landscape texture is kept at a size fit for `cell_pixels`.
pub fn load(plugins: &[PathBuf], world: &str, overlay: &[String], assets: &Assets, cell_pixels: u32) -> Result<Loaded> {
    let mut reader = Reader::default();
    for path in plugins {
        reader.read_plugin(path, world, overlay, assets)?;
        println!(
            "  {}: {} cells with landscape, {} in Overlay Worlds, {} references, {} map markers so far",
            path.display(),
            reader.main_land.len(),
            reader.overlay_land.len(),
            reader.references.len(),
            reader.markers.len()
        );
    }
    if !reader.worlds.values().any(|&overlay| !overlay) {
        return Err(anyhow!("no plugin defines the World {world}"));
    }
    Ok(reader.finish(assets, cell_pixels))
}

/// What a build of a `tes5` Game does, as asked on the command line.
pub struct Choice<'a> {
    /// Rebuild the Locations and keep every tile.
    pub locations_only: bool,
    /// Render the Terrain of these Plugin Sets only, by id; empty for all.
    pub only: &'a [String],
    /// Render the Terrain of these Worlds only, by id; empty for all.
    pub worlds: &'a [String],
}

/// A World the Map shows: the main one, with its Overlay Worlds drawn into it, or one of the
/// other Worlds the Map can switch to.
struct WorldPlan<'a> {
    /// Its id on the site.
    id: String,
    editor_id: &'a str,
    overlay: &'a [String],
    /// Its data folder: the Game's for the main World, `worlds/<id>/` in it for the others.
    out: PathBuf,
    /// The folder relative to the Game's, as the site finds it.
    root: String,
    main: bool,
    /// Whether only the Cells within the bounds of its navmeshes are drawn.
    navmesh_bounds: bool,
}

/// What building a World gives: its manifest, still to be written, and its name.
struct BuiltWorld {
    manifest: Manifest,
    entries: Vec<Option<ManifestSet>>,
    missing_textures: Vec<String>,
    name: Option<Names>,
}

/// Builds the Terrain and the Locations of a Game of the `tes5` format: its main World with the
/// Overlay Worlds, and each of the other Worlds listed under `worlds`, each into a folder of its own.
pub fn build(game: &str, out: &Path, sets: &SetsFile, paths: &LocalPaths, choice: &Choice, in_area: impl Fn(&Grid) -> bool) -> Result<()> {
    let total = Instant::now();
    let main = sets.world.as_deref().context("the Game names no world")?;
    let dirs = vec![paths.game_dir(game)?];
    println!(
        "{} Plugin Sets of the World {main} and {} other Worlds, {} pixels per Cell, zoom {}..{}",
        sets.sets.len(),
        sets.worlds.len(),
        sets.cell_pixels,
        sets.min_zoom,
        sets.max_zoom()
    );
    println!("data files: {}", dirs[0].display());

    let mut assets = Assets::new(dirs.clone());
    for archive in sets.sets.iter().flat_map(|set| &set.archives) {
        let path = find_file(&dirs, archive)?;
        println!("archive: {}", path.display());
        assets.add_archive(&path)?;
    }

    // The icons of the map markers, by marker type.
    let icons = match assets.read("interface\\map.swf") {
        Some(movie) => icons::marker_icons(&movie)?,
        None => {
            println!("warning: no interface\\map.swf in the archives: map markers have no icons");
            Vec::new()
        }
    };

    let mut plans = vec![WorldPlan { id: main.to_ascii_lowercase(), editor_id: main, overlay: &sets.overlay, out: out.to_path_buf(), root: String::new(), main: true, navmesh_bounds: false }];
    for world in &sets.worlds {
        let root = format!("worlds/{}/", world.id);
        plans.push(WorldPlan { id: world.id.clone(), editor_id: &world.world, overlay: &[], out: out.join(&root), root, main: false, navmesh_bounds: world.navmesh_bounds });
    }
    for id in choice.worlds {
        if !plans.iter().any(|plan| &plan.id == id) {
            return Err(anyhow!("no World {id} in the Game; its Worlds are {}", plans.iter().map(|plan| plan.id.as_str()).collect::<Vec<_>>().join(", ")));
        }
    }
    // Doors name the World they lead into by its editor ID.
    let ids: HashMap<String, String> = plans.iter().map(|plan| (plan.editor_id.to_ascii_lowercase(), plan.id.clone())).collect();

    let mut built = Vec::new();
    for plan in &plans {
        println!("\n== World {} ({})", plan.editor_id, plan.id);
        let render = !choice.locations_only && (choice.worlds.is_empty() || choice.worlds.contains(&plan.id));
        built.push(build_world(plan, sets, &dirs, &assets, &icons, &ids, render, choice.only, &in_area)?);
    }
    let worlds: Vec<ManifestWorld> = plans
        .iter()
        .zip(&built)
        .map(|(plan, world)| {
            let names = world.name.clone().unwrap_or_else(|| Names { en: plan.editor_id.to_string(), ru: None });
            ManifestWorld { id: plan.id.clone(), name: names.en, ru: names.ru, root: plan.root.clone() }
        })
        .collect();
    let mut worlds = Some(worlds).filter(|worlds| worlds.len() > 1);
    for (plan, world) in plans.iter().zip(built) {
        let mut manifest = world.manifest;
        if plan.main {
            manifest.worlds = worlds.take().unwrap_or_default();
        }
        println!("\n== Manifest of {}", plan.id);
        write_manifest(&plan.out, manifest, world.entries, sets, world.missing_textures, plan.main)?;
    }
    println!("done in {:.1}s", total.elapsed().as_secs_f32());
    Ok(())
}

/// Builds one World: the Terrain of each Plugin Set when `render`, and its Locations, into the
/// World's folder.
#[allow(clippy::too_many_arguments)]
fn build_world(
    plan: &WorldPlan,
    sets: &SetsFile,
    dirs: &[PathBuf],
    assets: &Assets,
    icons: &[Option<icons::Icon>],
    ids: &HashMap<String, String>,
    render: bool,
    only: &[String],
    in_area: &impl Fn(&Grid) -> bool,
) -> Result<BuiltWorld> {
    let manifest = Manifest {
        build: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        cell_size: sets.format.cell_size(),
        min_zoom: sets.min_zoom,
        max_native_zoom: sets.max_zoom(),
        water: format!("#{:02x}{:02x}{:02x}", sets.water[0], sets.water[1], sets.water[2]),
        transport: None,
        sets: Vec::new(),
        worlds: Vec::new(),
    };
    let wanted = |set: &PluginSet| render && (only.is_empty() || only.contains(&set.id));
    let mut icons_used = HashSet::new();
    let mut seen = HashSet::new();
    let mut entries: Vec<Option<ManifestSet>> = Vec::new();
    let mut missing_textures = Vec::new();
    let mut name = None;
    // Each set is drawn with everything loaded before it, as the game would show it.
    let mut plugins: Vec<PathBuf> = Vec::new();
    let mut always_shown: HashSet<Grid> = HashSet::new();
    for (step, set) in sets.sets.iter().enumerate() {
        let started = Instant::now();
        println!("\n[{}/{}] {}", step + 1, sets.sets.len(), set.name);
        for plugin in &set.plugins {
            plugins.push(find_file(dirs, plugin)?);
        }
        let loaded = load(&plugins, plan.editor_id, plan.overlay, assets, sets.cell_pixels)?;
        let Loaded { name: world_name, mut land, placements, markers, doors, holds, areas, navmesh_bounds } = loaded;
        name = world_name.or(name);
        if plan.navmesh_bounds {
            match navmesh_bounds {
                Some(bounds) => {
                    land.keep_within(bounds);
                    println!("  within the navmeshes: x {}..{}, y {}..{}", bounds[0], bounds[2], bounds[1], bounds[3]);
                }
                None => println!("  no navmeshes: all landscape is drawn"),
            }
        }
        let defined = land.cells();
        if set.locked {
            always_shown.extend(&defined);
        }
        let written = if wanted(set) {
            let mut objects = Objects::new(CELL_SIZE);
            println!("  {} objects placed, reading their models", placements.len());
            objects.add_placed(&set.id, placements, |mesh| assets.model(mesh), |name| assets.texture(name));
            println!("  {} models placed {} times", objects.models(), objects.placed());
            let solid: HashSet<Grid> = always_shown.iter().chain(&defined).copied().collect();
            let cells: Vec<Grid> = defined.iter().copied().filter(in_area).collect();
            let written = render_terrain(&land, Some(&objects), &cells, Some(&solid), &plan.out.join("tiles").join(&set.id), sets, sets.cell_pixels, started)?;
            crate::report_missing_models(objects);
            written
        } else {
            println!("  Terrain tiles kept as they are");
            0
        };
        let bounds = bounds_of(&defined);
        println!("  {} cells, {written} tiles written, x {}..{}, y {}..{}, {:.1}s", defined.len(), bounds[0], bounds[2], bounds[1], bounds[3], started.elapsed().as_secs_f32());

        let (mut found, used) = locations::locations(&markers, &doors, &sets.markers, icons, ids);
        // The Holds are those of the main World.
        if plan.main {
            let mut tinted = locations::inland(&defined, &land.dry_cells());
            if let Some(border) = &sets.holds.border {
                match areas.get(&border.to_ascii_lowercase()) {
                    Some(polygons) => tinted.retain(|&grid| locations::within(grid, polygons)),
                    None => println!("  no region {border} for the border of the Holds"),
                }
            }
            found.regions = locations::holds(&holds, &tinted, &markers, &sets.markers.capitals, &sets.holds.colours);
        }
        locations::drop_earlier(&mut found, &mut seen);
        icons_used.extend(used);
        println!(
            "  {} settlements, {} landmarks, {} interior entrances ({} into other Worlds), {} holds",
            found.settlements.len(),
            found.landmarks.len(),
            found.entrances.len(),
            found.entrances.iter().filter(|entrance| entrance.to.is_some()).count(),
            found.regions.iter().filter(|hold| !hold.continues).count()
        );
        write_locations(&plan.out, set, &found)?;
        entries.push(Some(manifest_set(set, sets.max_zoom(), &defined, Some(format!("locations/{}.json", set.id)))));
        missing_textures.append(&mut land.missing_textures);
    }
    write_icons(&plan.out, icons, &icons_used)?;
    Ok(BuiltWorld { manifest, entries, missing_textures, name })
}

/// Writes the icons of the map marker types in `used` to `icons/` in `out`.
fn write_icons(out: &Path, icons: &[Option<icons::Icon>], used: &HashSet<u16>) -> Result<()> {
    let dir = out.join("icons");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut written = 0;
    for icon in used.iter().filter_map(|&kind| icons.get(kind as usize)?.as_ref()) {
        let path = out.join(locations::icon_path(icon));
        fs::write(&path, &icon.svg).with_context(|| format!("writing {}", path.display()))?;
        written += 1;
    }
    println!("{written} map marker icons written to {}", dir.display());
    Ok(())
}

#[cfg(test)]
#[path = "tests/skyrim.rs"]
mod tests;
