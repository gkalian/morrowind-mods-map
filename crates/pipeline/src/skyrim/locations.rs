//! Skyrim's Locations (ADR 0005): Settlements and Landmarks from the map markers, Interior
//! Entrances from the doors that lead out of the World, Regions from the Holds.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tes3::land::Grid;

use super::icons::Icon;
use super::{Door, Hold, Marker, Names, CELL_SIZE};
use crate::config::MarkersConfig;
use crate::locations::{connected_parts, entrances_of, middle, round, Entrance, Landmark, Locations, RegionArea, Settlement, WorldLink};

/// How far from a map marker of its name, in Cells, an Interior Entrance is left out.
const MARKED_ENTRANCE: f32 = 1.0;

/// Colours for the Holds that `skyrim.toml` does not colour.
const HOLD_COLOURS: [[u8; 3]; 12] = [
    [0xc8, 0x6b, 0x4a],
    [0x5b, 0x8e, 0x7d],
    [0xd4, 0xa5, 0x3c],
    [0x6a, 0x7f, 0xb5],
    [0xa0, 0x5c, 0x8f],
    [0x8a, 0xa8, 0x4b],
    [0x4f, 0x9d, 0xb8],
    [0xb8, 0x82, 0x5a],
    [0x7b, 0x6c, 0xa8],
    [0xc2, 0x5d, 0x6b],
    [0x5f, 0xa0, 0x5f],
    [0x9c, 0x9c, 0x5a],
];

/// The Locations the markers and doors make, and the marker types whose icons they use.
/// `icons` is by marker type; `worlds` gives the id on the site of each World the Map shows, by
/// its editor ID in lower case: an entrance into one of them links to it.
pub fn locations(markers: &[Marker], doors: &[Door], config: &MarkersConfig, icons: &[Option<Icon>], worlds: &HashMap<String, String>) -> (Locations, BTreeSet<u16>) {
    let mut out = Locations::default();
    let mut used = BTreeSet::new();
    for marker in markers {
        let [x, y] = [marker.position[0], marker.position[1]].map(|value| round(value / CELL_SIZE));
        let symbol = icons.get(marker.kind as usize).and_then(Option::as_ref);
        let icon = symbol.map(|icon| {
            used.insert(marker.kind);
            icon_path(icon)
        });
        let Names { en: name, ru } = marker.names.clone();
        if config.settlements.contains(&marker.kind) {
            out.settlements.push(Settlement { name, ru, x, y, cells: vec![(x.floor() as i32, y.floor() as i32)], icon });
        } else {
            out.landmarks.push(Landmark { name, ru, x, y, icon, kind: symbol.map(|icon| icon.name.clone()) });
        }
    }

    let mut by_name: BTreeMap<&Names, Vec<&Door>> = BTreeMap::new();
    for door in doors.iter().filter(|door| !config.ignored_interiors.contains(&door.names.en)) {
        by_name.entry(&door.names).or_default().push(door);
    }
    for (names, doors) in by_name {
        let cells = |door: &Door| [door.position[0] / CELL_SIZE, door.position[1] / CELL_SIZE];
        for [x, y] in entrances_of(doors.iter().map(|door| cells(door)).collect()) {
            // A map marker of the same name close by already names the place.
            let marked = markers.iter().any(|marker| {
                marker.names.en == names.en && (marker.position[0] / CELL_SIZE - x).hypot(marker.position[1] / CELL_SIZE - y) <= MARKED_ENTRANCE
            });
            if !marked {
                // An entrance of several doors leads where the door nearest its middle does.
                let nearest = doors.iter().min_by(|a, b| {
                    let distance = |door: &Door| {
                        let [door_x, door_y] = cells(door);
                        (door_x - x).hypot(door_y - y)
                    };
                    distance(a).total_cmp(&distance(b))
                });
                let to = nearest.and_then(|door| door.to.as_ref()).and_then(|(world, arrival)| {
                    Some(WorldLink { world: worlds.get(world)?.clone(), x: round(arrival[0] / CELL_SIZE), y: round(arrival[1] / CELL_SIZE) })
                });
                out.entrances.push(Entrance { name: names.en.clone(), ru: names.ru.clone(), x, y, to });
            }
        }
    }

    out.settlements.sort_by(|a, b| (&a.name, a.x.to_bits(), a.y.to_bits()).cmp(&(&b.name, b.x.to_bits(), b.y.to_bits())));
    out.landmarks.sort_by(|a, b| (&a.name, a.x.to_bits(), a.y.to_bits()).cmp(&(&b.name, b.x.to_bits(), b.y.to_bits())));
    out.entrances.sort_by(|a, b| (&a.name, a.x.to_bits(), a.y.to_bits()).cmp(&(&b.name, b.x.to_bits(), b.y.to_bits())));
    (out, used)
}

/// The Cells of `cells` that are not open sea: those with land above the water, and the lakes
/// they close in. The sea is what reaches the edge of the World through Cells without dry land.
pub fn inland(cells: &[Grid], dry: &[Grid]) -> Vec<Grid> {
    let dry: HashSet<Grid> = dry.iter().copied().collect();
    if cells.is_empty() {
        return Vec::new();
    }
    let [west, south, east, north] = crate::bounds_of(cells);
    // Flood the sea from a ring of Cells just outside the World.
    let mut sea: HashSet<Grid> = HashSet::new();
    let mut next: Vec<Grid> = Vec::new();
    for x in west - 1..=east + 1 {
        next.extend([(x, south - 1), (x, north + 1)]);
    }
    for y in south..=north {
        next.extend([(west - 1, y), (east + 1, y)]);
    }
    while let Some(grid) = next.pop() {
        let outside = grid.0 < west - 1 || grid.0 > east + 1 || grid.1 < south - 1 || grid.1 > north + 1;
        if outside || dry.contains(&grid) || !sea.insert(grid) {
            continue;
        }
        next.extend([(grid.0 + 1, grid.1), (grid.0 - 1, grid.1), (grid.0, grid.1 + 1), (grid.0, grid.1 - 1)]);
    }
    cells.iter().copied().filter(|grid| !sea.contains(grid)).collect()
}

/// Whether some of a Cell lies within the polygons: its middle or one of its corners.
pub fn within(grid: Grid, polygons: &[Vec<[f32; 2]>]) -> bool {
    let (x, y) = (grid.0 as f32, grid.1 as f32);
    let points = [[x + 0.5, y + 0.5], [x, y], [x + 1.0, y], [x, y + 1.0], [x + 1.0, y + 1.0]];
    points.iter().any(|&point| polygons.iter().any(|polygon| inside(point, polygon)))
}

/// Whether a point lies inside a polygon, by counting the edges a ray from it crosses.
fn inside([x, y]: [f32; 2], polygon: &[[f32; 2]]) -> bool {
    let mut inside = false;
    for (i, &[x1, y1]) in polygon.iter().enumerate() {
        let [x2, y2] = polygon[(i + 1) % polygon.len()];
        if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
            inside = !inside;
        }
    }
    inside
}

/// The Holds as Regions. The plugins do not draw their borders, so each of the `inland` Cells
/// goes to the Hold of the nearest place known to lie in one. A piece of a Hold cut off from its
/// largest part and touching other Holds then goes to the Hold it touches most: a single Cell
/// can name a location its neighbours do not. A Hold's name stands at the capital marker in its
/// area, or in the middle of its largest part when it has none.
pub fn holds(holds: &[Hold], inland: &[Grid], markers: &[Marker], capitals: &[u16], colours: &BTreeMap<String, [u8; 3]>) -> Vec<RegionArea> {
    let nearest = |x: f32, y: f32| -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (index, hold) in holds.iter().enumerate() {
            for [sx, sy] in &hold.seeds {
                let distance = (sx - x).powi(2) + (sy - y).powi(2);
                if best.is_none_or(|(least, _)| distance < least) {
                    best = Some((distance, index));
                }
            }
        }
        best.map(|(_, index)| index)
    };
    let mut hold_of: HashMap<Grid, usize> = HashMap::new();
    for &grid in inland {
        if let Some(hold) = nearest(grid.0 as f32 + 0.5, grid.1 as f32 + 0.5) {
            hold_of.insert(grid, hold);
        }
    }
    // Moving a piece can cut off another, so this runs a few times.
    for _ in 0..4 {
        let mut moved = false;
        for hold in 0..holds.len() {
            let own: Vec<Grid> = hold_of.iter().filter(|(_, &of)| of == hold).map(|(&grid, _)| grid).collect();
            let mut parts = connected_parts(&own, false);
            parts.sort_by_key(|part| std::cmp::Reverse((part.len(), std::cmp::Reverse(part.iter().min().copied()))));
            for part in parts.iter().skip(1) {
                let mut touching: BTreeMap<usize, usize> = BTreeMap::new();
                for &(x, y) in part {
                    for neighbour in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                        match hold_of.get(&neighbour) {
                            Some(&other) if other != hold => *touching.entry(other).or_default() += 1,
                            _ => {}
                        }
                    }
                }
                // An island across the sea stays.
                let Some((&other, _)) = touching.iter().max_by_key(|(&other, &count)| (count, std::cmp::Reverse(other))) else { continue };
                for grid in part {
                    hold_of.insert(*grid, other);
                }
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let mut cells: Vec<Vec<Grid>> = vec![Vec::new(); holds.len()];
    for (grid, hold) in hold_of {
        cells[hold].push(grid);
    }
    let mut capital: Vec<Option<&Marker>> = vec![None; holds.len()];
    let mut capital_markers: Vec<&Marker> = markers.iter().filter(|marker| capitals.contains(&marker.kind)).collect();
    capital_markers.sort_by(|a, b| a.names.cmp(&b.names));
    for marker in capital_markers {
        if let Some(hold) = nearest(marker.position[0] / CELL_SIZE, marker.position[1] / CELL_SIZE) {
            capital[hold].get_or_insert(marker);
        }
    }

    holds
        .iter()
        .zip(cells)
        .zip(capital)
        .filter(|((_, cells), _)| !cells.is_empty())
        .map(|((hold, mut cells), capital)| {
            let (x, y) = match capital {
                Some(marker) => (round(marker.position[0] / CELL_SIZE), round(marker.position[1] / CELL_SIZE)),
                None => {
                    let largest = connected_parts(&cells, false).into_iter().max_by_key(|part| (part.len(), part.iter().min().copied())).unwrap_or_default();
                    middle(&largest)
                }
            };
            cells.sort_unstable();
            let [r, g, b] = colours.get(&hold.editor_id).copied().unwrap_or_else(|| {
                // A sum of the bytes, so the colour stays the same from one build of the tool to the next.
                let sum = hold.editor_id.bytes().fold(0usize, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte as usize));
                HOLD_COLOURS[sum % HOLD_COLOURS.len()]
            });
            RegionArea {
                id: hold.editor_id.clone(),
                // The game writes "the Pale" and "the Reach" to fit into sentences.
                name: capitalized(&hold.names.en),
                ru: hold.names.ru.clone(),
                color: format!("#{r:02x}{g:02x}{b:02x}"),
                x,
                y,
                cells,
                continues: false,
                approximate: true,
            }
        })
        .collect()
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Where the file of an icon is, from the data folder of the Game.
pub fn icon_path(icon: &Icon) -> String {
    format!("icons/{}.svg", icon.name)
}

/// Leaves out of `locations` what an earlier Plugin Set already has, as the Map shows the
/// Locations of every set it shows; `seen` collects what each set has.
pub fn drop_earlier(locations: &mut Locations, seen: &mut HashSet<String>) {
    let key = |kind: &str, name: &str, x: f32, y: f32| format!("{kind}|{name}|{x}|{y}");
    let mut fresh = |key: String| seen.insert(key);
    locations.settlements.retain(|place| fresh(key("settlement", &place.name, place.x, place.y)));
    locations.landmarks.retain(|place| fresh(key("landmark", &place.name, place.x, place.y)));
    locations.entrances.retain(|place| fresh(key("entrance", &place.name, place.x, place.y)));
    // A later set redraws the Holds whole; their names are shown once.
    for region in &mut locations.regions {
        region.continues = !fresh(key("region", &region.id, 0.0, 0.0));
    }
}

#[cfg(test)]
#[path = "../tests/skyrim_locations.rs"]
mod tests;
