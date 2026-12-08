//! Skyrim's Locations (ADR 0005): Settlements and Landmarks from the map markers, Interior
//! Entrances from the doors that lead out of the World, Regions from the Holds.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use tes3::land::Grid;

use super::icons::Icon;
use super::{Door, Hold, Marker, Names, CELL_SIZE};
use crate::config::MarkersConfig;
use crate::locations::{connected_parts, entrances_of, middle, round, Entrance, Landmark, Locations, RegionArea, Settlement};

/// Colours of the Holds, given in the order of their editor IDs.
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
/// `icons` is by marker type.
pub fn locations(markers: &[Marker], doors: &[Door], config: &MarkersConfig, icons: &[Option<Icon>]) -> (Locations, BTreeSet<u16>) {
    let mut out = Locations::default();
    let mut used = BTreeSet::new();
    for marker in markers {
        let [x, y] = [marker.position[0], marker.position[1]].map(|value| round(value / CELL_SIZE));
        let icon = icons.get(marker.kind as usize).and_then(Option::as_ref).map(|icon| {
            used.insert(marker.kind);
            icon_path(icon)
        });
        let Names { en: name, ru } = marker.names.clone();
        if config.settlements.contains(&marker.kind) {
            out.settlements.push(Settlement { name, ru, x, y, cells: vec![(x.floor() as i32, y.floor() as i32)], icon });
        } else {
            out.landmarks.push(Landmark { name, ru, x, y, icon });
        }
    }

    let mut by_name: BTreeMap<&Names, Vec<[f32; 2]>> = BTreeMap::new();
    for door in doors.iter().filter(|door| !config.ignored_interiors.contains(&door.names.en)) {
        by_name.entry(&door.names).or_default().push([door.position[0] / CELL_SIZE, door.position[1] / CELL_SIZE]);
    }
    for (names, positions) in by_name {
        for [x, y] in entrances_of(positions) {
            out.entrances.push(Entrance { name: names.en.clone(), ru: names.ru.clone(), x, y });
        }
    }

    out.settlements.sort_by(|a, b| (&a.name, a.x.to_bits(), a.y.to_bits()).cmp(&(&b.name, b.x.to_bits(), b.y.to_bits())));
    out.landmarks.sort_by(|a, b| (&a.name, a.x.to_bits(), a.y.to_bits()).cmp(&(&b.name, b.x.to_bits(), b.y.to_bits())));
    out.entrances.sort_by(|a, b| (&a.name, a.x.to_bits(), a.y.to_bits()).cmp(&(&b.name, b.x.to_bits(), b.y.to_bits())));
    (out, used)
}

/// The Holds as Regions. The plugins do not draw their borders, so each of the `dry` Cells goes
/// to the Hold of the nearest place known to lie in one. A Hold's name stands at the capital
/// marker in its area, or in the middle of its largest part when it has none.
pub fn holds(holds: &[Hold], dry: &[Grid], markers: &[Marker], capitals: &[u16]) -> Vec<RegionArea> {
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
    let mut cells: Vec<Vec<Grid>> = vec![Vec::new(); holds.len()];
    for &grid in dry {
        if let Some(hold) = nearest(grid.0 as f32 + 0.5, grid.1 as f32 + 0.5) {
            cells[hold].push(grid);
        }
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
        .enumerate()
        .filter(|(_, ((_, cells), _))| !cells.is_empty())
        .map(|(index, ((hold, mut cells), capital))| {
            let (x, y) = match capital {
                Some(marker) => (round(marker.position[0] / CELL_SIZE), round(marker.position[1] / CELL_SIZE)),
                None => {
                    let largest = connected_parts(&cells, false).into_iter().max_by_key(|part| (part.len(), part.iter().min().copied())).unwrap_or_default();
                    middle(&largest)
                }
            };
            cells.sort_unstable();
            let [r, g, b] = HOLD_COLOURS[index % HOLD_COLOURS.len()];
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
