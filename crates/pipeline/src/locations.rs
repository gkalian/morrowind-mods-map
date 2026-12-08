use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use tes3::esp::{Cell, ObjectFlags, Plugin, Reference, Region};

use tes3::land::Grid;
use crate::russian::cyrillic;

/// Side of a Cell in game units.
pub const CELL_SIZE: f32 = 8192.0;

/// An object placed in the world, named by the plugin that first placed it, in lower case,
/// and its reference number there. Later plugins that move or delete it use the same key.
pub type ReferenceKey = (String, u32);

/// The file name of a plugin, in lower case, as other plugins list it among their masters.
pub fn plugin_file(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// The masters of a plugin, in lower case, in the order its references count them from one.
pub fn masters_of(plugin: &Plugin) -> Vec<String> {
    plugin
        .header()
        .map(|header| header.masters.iter().map(|(name, _)| name.to_ascii_lowercase()).collect())
        .unwrap_or_default()
}

/// The key of a reference in the plugin `file`; `None` when it names a master the plugin does not have.
pub fn reference_key(file: &str, masters: &[String], reference: &Reference) -> Option<ReferenceKey> {
    let owner = match reference.mast_index {
        0 => file.to_string(),
        index => masters.get(index as usize - 1)?.clone(),
    };
    Some((owner, reference.refr_index))
}

/// The Locations of one Plugin Set. Positions are in Cells, east and north.
#[derive(Default, Serialize)]
pub struct Locations {
    pub settlements: Vec<Settlement>,
    /// Places with a map marker of their own that are not Settlements: the Map draws them with
    /// the marker's icon. Only Skyrim has them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub landmarks: Vec<Landmark>,
    pub entrances: Vec<Entrance>,
    pub regions: Vec<RegionArea>,
    /// Cells that an earlier Plugin Set had named and this one renames or leaves nameless.
    pub renamed: Vec<Grid>,
    /// Cells where this set deletes or moves doors that an earlier Plugin Set placed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cleared: Vec<Grid>,
}

#[derive(Serialize)]
pub struct Settlement {
    pub name: String,
    /// The Russian name, where the Russian release has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ru: Option<String>,
    pub x: f32,
    pub y: f32,
    pub cells: Vec<Grid>,
    /// The icon of its map marker, as a path from the data folder of the Game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Serialize)]
pub struct Landmark {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ru: Option<String>,
    pub x: f32,
    pub y: f32,
    /// The icon of its map marker, as a path from the data folder of the Game.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The type of its map marker: the name of the marker's symbol in the game's map movie, such
    /// as `cave` or `nordicruin`. The Map names the type from it.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Serialize)]
pub struct Entrance {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ru: Option<String>,
    pub x: f32,
    pub y: f32,
    /// For an entrance into another World the Map shows: that World and where its door brings
    /// the player.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<WorldLink>,
}

/// A place in another World of the Game, in its Cells.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldLink {
    /// The World's id on the site.
    pub world: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Serialize)]
pub struct RegionArea {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ru: Option<String>,
    pub color: String,
    /// Where the name is written: the middle of the Region's largest connected part.
    pub x: f32,
    pub y: f32,
    pub cells: Vec<Grid>,
    /// Set when an earlier Plugin Set already has a Region of this name: these Cells extend
    /// that Region, and the name is not shown a second time.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub continues: bool,
    /// Set when the plugins do not draw the borders and the pipeline guessed them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub approximate: bool,
}

/// Collects Locations from plugins as they load. What a Plugin Set adds or changes belongs to
/// that set; what it merely repeats from an earlier set stays with the earlier one.
#[derive(Default)]
pub struct Collector {
    // The world as it stands after every plugin loaded so far.
    names: HashMap<Grid, String>,
    region_of: HashMap<Grid, String>,
    regions: HashMap<String, (String, [u8; 4])>,
    // Doors into interiors placed by the Plugin Sets finished so far, in Cells.
    doors: HashMap<ReferenceKey, [f32; 2]>,
    // What the current Plugin Set has added or changed.
    set_names: HashMap<Grid, String>,
    set_region_of: HashMap<Grid, String>,
    // Each door by its key: the interior it leads to and where it stands, in Cells.
    set_doors: HashMap<ReferenceKey, (String, [f32; 2])>,
    set_renamed: Vec<Grid>,
    set_cleared: Vec<Grid>,
    // Names of the Regions that the Plugin Sets finished so far have.
    region_names: HashSet<String>,
    /// Set while loading the plugins of a set in Russian: a Region renamed in Cyrillic keeps the
    /// English name it had, or takes the Russian one when it had none, which is its Russian name too.
    pub russian: bool,
    // Russian names of the Regions, by id, from plugins in Russian.
    regions_ru: HashMap<String, String>,
}

impl Collector {
    pub fn load_plugin(&mut self, path: &Path) -> Result<()> {
        let plugin = Plugin::from_path_filtered(path, |tag| matches!(&tag, b"TES3" | b"CELL" | b"REGN"))
            .with_context(|| format!("loading {}", path.display()))?;
        let file = plugin_file(path);
        let masters = masters_of(&plugin);

        for region in plugin.objects_of_type::<Region>() {
            let id = region.id.to_ascii_lowercase();
            let mut name = region.name.clone();
            if let Some(ru) = self.russian.then(|| cyrillic(&region.name)).flatten() {
                name = self.regions.get(&id).map_or_else(|| ru.clone(), |(known, _)| known.clone());
                self.regions_ru.insert(id.clone(), ru);
            }
            self.regions.insert(id, (name, region.map_color));
        }

        for cell in plugin.objects_of_type::<Cell>() {
            if cell.is_interior() || cell.flags.contains(ObjectFlags::DELETED) {
                continue;
            }
            let grid = cell.data.grid;

            let before = self.names.get(&grid).map_or("", String::as_str);
            if before != cell.name {
                if !before.is_empty() && !self.set_names.contains_key(&grid) {
                    self.set_renamed.push(grid);
                }
                if cell.name.is_empty() {
                    self.names.remove(&grid);
                    self.set_names.remove(&grid);
                } else {
                    self.names.insert(grid, cell.name.clone());
                    self.set_names.insert(grid, cell.name.clone());
                }
            }

            if let Some(region) = &cell.region {
                let region = region.to_ascii_lowercase();
                if self.region_of.get(&grid) != Some(&region) {
                    self.region_of.insert(grid, region.clone());
                    self.set_region_of.insert(grid, region);
                }
            }

            for reference in cell.references.values() {
                let Some(key) = reference_key(&file, &masters, reference) else { continue };
                // A door deleted or moved is no longer where it stood.
                if self.set_doors.remove(&key).is_none() {
                    if let Some([x, y]) = self.doors.get(&key) {
                        self.set_cleared.push((x.floor() as i32, y.floor() as i32));
                    }
                }
                if reference.deleted == Some(true) {
                    continue;
                }
                // Only a door into an interior names its destination Cell.
                let Some(destination) = &reference.destination else { continue };
                if destination.cell.is_empty() {
                    continue;
                }
                let [x, y, _] = reference.translation;
                self.set_doors.insert(key, (destination.cell.clone(), [x / CELL_SIZE, y / CELL_SIZE]));
            }
        }
        Ok(())
    }

    /// Returns the Locations of the Plugin Set loaded since the last call.
    /// Regions keep only Cells that have land.
    pub fn finish_set(&mut self, land: &HashSet<Grid>) -> Locations {
        let mut out = Locations::default();

        let mut by_name: BTreeMap<String, Vec<Grid>> = BTreeMap::new();
        for (grid, name) in self.set_names.drain() {
            by_name.entry(name).or_default().push(grid);
        }
        for (name, cells) in by_name {
            // Far-apart groups of Cells that share a name are separate Settlements.
            for mut part in connected_parts(&cells, true) {
                let (x, y) = middle(&part);
                part.sort_unstable();
                out.settlements.push(Settlement { name: name.clone(), ru: None, x, y, cells: part, icon: None });
            }
        }

        let mut doors: BTreeMap<String, Vec<[f32; 2]>> = BTreeMap::new();
        for (key, (name, position)) in self.set_doors.drain() {
            doors.entry(name).or_default().push(position);
            // A door keeps the place where the plugin that first placed it put it.
            self.doors.entry(key).or_insert(position);
        }
        for (name, positions) in doors {
            for [x, y] in entrances_of(positions) {
                out.entrances.push(Entrance { name: name.clone(), ru: None, x, y, to: None });
            }
        }

        let mut by_region: BTreeMap<String, Vec<Grid>> = BTreeMap::new();
        for (grid, region) in self.set_region_of.drain() {
            if land.contains(&grid) {
                by_region.entry(region).or_default().push(grid);
            }
        }
        let mut set_region_names = Vec::new();
        for (id, mut cells) in by_region {
            let Some((name, color)) = self.regions.get(&id) else { continue };
            // Every Region is called "... Region"; the Map says so by how it draws the name.
            let name = name.strip_suffix(" Region").unwrap_or(name).to_string();
            let largest = connected_parts(&cells, false)
                .into_iter()
                .max_by_key(|part| (part.len(), part.iter().min().copied()))
                .unwrap_or_default();
            let (x, y) = middle(&largest);
            cells.sort_unstable();
            out.regions.push(RegionArea {
                ru: self.regions_ru.get(&id).cloned(),
                id,
                continues: self.region_names.contains(&name),
                name: name.clone(),
                color: format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
                x,
                y,
                cells,
                approximate: false,
            });
            set_region_names.push(name);
        }
        self.region_names.extend(set_region_names);

        out.settlements.sort_by(|a, b| (&a.name, a.x.to_bits()).cmp(&(&b.name, b.x.to_bits())));
        out.entrances.sort_by(|a, b| (&a.name, a.x.to_bits()).cmp(&(&b.name, b.x.to_bits())));
        out.renamed = std::mem::take(&mut self.set_renamed);
        out.renamed.sort_unstable();
        out.renamed.dedup();
        out.cleared = std::mem::take(&mut self.set_cleared);
        out.cleared.sort_unstable();
        out.cleared.dedup();
        out
    }
}

/// Where the Interior Entrances of one interior stand, given where its doors stand, in Cells:
/// doors within a Cell's width of each other are one Interior Entrance.
pub fn entrances_of(mut doors: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    doors.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut groups: Vec<Vec<[f32; 2]>> = Vec::new();
    for position in doors {
        let near = groups.iter_mut().find(|group| {
            let [x, y] = centre(group);
            (x - position[0]).hypot(y - position[1]) < 1.0
        });
        match near {
            Some(group) => group.push(position),
            None => groups.push(vec![position]),
        }
    }
    groups.iter().map(|group| centre(group).map(round)).collect()
}

fn centre(positions: &[[f32; 2]]) -> [f32; 2] {
    let count = positions.len() as f32;
    [
        positions.iter().map(|p| p[0]).sum::<f32>() / count,
        positions.iter().map(|p| p[1]).sum::<f32>() / count,
    ]
}

pub fn round(value: f32) -> f32 {
    (value * 1000.0).round() / 1000.0
}

/// Middle of a group of Cells, in Cells.
pub(crate) fn middle(cells: &[Grid]) -> (f32, f32) {
    let count = cells.len().max(1) as f32;
    let x = cells.iter().map(|g| g.0 as f32 + 0.5).sum::<f32>() / count;
    let y = cells.iter().map(|g| g.1 as f32 + 0.5).sum::<f32>() / count;
    (round(x), round(y))
}

/// Splits Cells into groups of neighbours. Diagonal neighbours count when `diagonal` is set.
pub(crate) fn connected_parts(cells: &[Grid], diagonal: bool) -> Vec<Vec<Grid>> {
    let mut left: HashSet<Grid> = cells.iter().copied().collect();
    let mut sorted = cells.to_vec();
    sorted.sort_unstable();

    let mut parts = Vec::new();
    for start in sorted {
        if !left.remove(&start) {
            continue;
        }
        let mut part = vec![start];
        let mut next = 0;
        while next < part.len() {
            let (x, y) = part[next];
            next += 1;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if (dx, dy) == (0, 0) || (!diagonal && dx != 0 && dy != 0) {
                        continue;
                    }
                    let neighbour = (x + dx, y + dy);
                    if left.remove(&neighbour) {
                        part.push(neighbour);
                    }
                }
            }
        }
        parts.push(part);
    }
    parts
}

#[cfg(test)]
#[path = "tests/locations.rs"]
mod tests;
