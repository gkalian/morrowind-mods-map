//! Skyrim's Locations (ADR 0005): Settlements and Landmarks from the map markers, Interior
//! Entrances from the doors that lead out of the World.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::icons::Icon;
use super::{Door, Marker, Names, CELL_SIZE};
use crate::config::MarkersConfig;
use crate::locations::{entrances_of, round, Entrance, Landmark, Locations, Settlement};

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
}

#[cfg(test)]
#[path = "../tests/skyrim_locations.rs"]
mod tests;
