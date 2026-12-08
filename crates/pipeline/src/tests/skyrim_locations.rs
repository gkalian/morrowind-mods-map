use super::*;

fn names(en: &str, ru: Option<&str>) -> Names {
    Names { en: en.to_string(), ru: ru.map(str::to_string) }
}

fn marker(en: &str, kind: u16, x: f32, y: f32) -> Marker {
    Marker { names: names(en, None), kind, position: [x * CELL_SIZE, y * CELL_SIZE, 0.0] }
}

fn door(en: &str, ru: Option<&str>, x: f32, y: f32) -> Door {
    Door { names: names(en, ru), position: [x * CELL_SIZE, y * CELL_SIZE, 0.0] }
}

fn icon(name: &str) -> Option<Icon> {
    Some(Icon { name: name.to_string(), svg: String::new() })
}

fn config(settlements: &[u16], ignored: &[&str]) -> MarkersConfig {
    MarkersConfig { settlements: settlements.to_vec(), ignored_interiors: ignored.iter().map(|name| name.to_string()).collect(), capitals: Vec::new() }
}

#[test]
fn markers_of_the_listed_types_are_settlements_and_the_others_landmarks() {
    let markers = [marker("Whiterun", 1, 3.5, -1.25), marker("Bleak Falls Barrow", 4, -2.0, 0.5), marker("Odd Place", 7, 0.0, 0.0)];
    let icons = [None, icon("city"), None, None, icon("cave")];
    let (locations, used) = locations(&markers, &[], &config(&[1], &[]), &icons);

    let whiterun = &locations.settlements[0];
    assert_eq!((whiterun.name.as_str(), whiterun.x, whiterun.y), ("Whiterun", 3.5, -1.25));
    assert_eq!(whiterun.cells, vec![(3, -2)]);
    assert_eq!(whiterun.icon.as_deref(), Some("icons/city.svg"));

    // A type the movie has no icon for still makes a Landmark, without one.
    let landmarks: Vec<_> = locations.landmarks.iter().map(|place| (place.name.as_str(), place.icon.as_deref())).collect();
    assert_eq!(landmarks, vec![("Bleak Falls Barrow", Some("icons/cave.svg")), ("Odd Place", None)]);
    assert_eq!(used.into_iter().collect::<Vec<_>>(), vec![1, 4]);
}

#[test]
fn doors_into_one_place_make_an_entrance_where_they_stand_together() {
    let doors = [
        door("Dragonsreach", Some("Драконий Предел"), 10.0, 10.0),
        door("Dragonsreach", Some("Драконий Предел"), 10.5, 10.0),
        door("Dragonsreach", Some("Драконий Предел"), 20.0, 10.0),
        door("Quick Test Cell", None, 0.0, 0.0),
    ];
    let (locations, used) = locations(&[], &doors, &config(&[], &["Quick Test Cell"]), &[]);
    let entrances: Vec<_> = locations.entrances.iter().map(|place| (place.name.as_str(), place.ru.as_deref(), place.x, place.y)).collect();
    assert_eq!(entrances, vec![("Dragonsreach", Some("Драконий Предел"), 10.25, 10.0), ("Dragonsreach", Some("Драконий Предел"), 20.0, 10.0)]);
    assert!(used.is_empty());
}

#[test]
fn a_later_set_leaves_out_what_an_earlier_one_has() {
    let icons = [None, icon("city")];
    let mut seen = HashSet::new();
    let (mut first, _) = locations(&[marker("Whiterun", 1, 3.0, 3.0)], &[door("Jorrvaskr", None, 3.0, 3.0)], &config(&[1], &[]), &icons);
    drop_earlier(&mut first, &mut seen);
    assert_eq!(first.settlements.len(), 1);

    let (mut second, _) = locations(
        &[marker("Whiterun", 1, 3.0, 3.0), marker("Whiterun", 1, 4.0, 3.0)],
        &[door("Jorrvaskr", None, 3.0, 3.0)],
        &config(&[1], &[]),
        &icons,
    );
    drop_earlier(&mut second, &mut seen);
    let settlements: Vec<_> = second.settlements.iter().map(|place| place.x).collect();
    assert_eq!(settlements, vec![4.0]);
    assert!(second.entrances.is_empty());
}

fn hold(editor_id: &str, en: &str, seeds: &[[f32; 2]]) -> Hold {
    Hold { editor_id: editor_id.to_string(), names: names(en, None), seeds: seeds.to_vec() }
}

#[test]
fn each_dry_cell_goes_to_the_hold_of_the_nearest_place_known_to_lie_in_one() {
    let holds = [hold("AHold", "West Hold", &[[0.5, 0.5]]), hold("BHold", "East Hold", &[[10.5, 0.5], [10.5, 5.5]])];
    let dry: Vec<Grid> = (0..=10).map(|x| (x, 0)).chain([(9, 6)]).collect();
    let regions = super::holds(&holds, &dry, &[], &[]);

    let cells: Vec<_> = regions.iter().map(|region| (region.id.as_str(), region.cells.clone())).collect();
    assert_eq!(cells, vec![("AHold", (0..=5).map(|x| (x, 0)).collect()), ("BHold", vec![(6, 0), (7, 0), (8, 0), (9, 0), (9, 6), (10, 0)])]);
    assert!(regions.iter().all(|region| region.approximate && !region.continues));
    assert_ne!(regions[0].color, regions[1].color);
}

#[test]
fn a_holds_name_stands_at_its_capital_or_else_in_the_middle_of_its_largest_part() {
    let holds = [hold("AHold", "West Hold", &[[0.5, 0.5]]), hold("BHold", "the East", &[[10.5, 0.5]]), hold("CHold", "Empty Hold", &[[50.5, 50.5]])];
    let dry: Vec<Grid> = vec![(0, 0), (1, 0), (2, 0), (10, 0), (11, 0)];
    let markers = [marker("West City", 36, 1.25, 0.75), marker("West Palace", 37, 0.5, 0.5), marker("Village", 3, 11.5, 0.5)];
    let regions = super::holds(&holds, &dry, &markers, &[36]);

    let places: Vec<_> = regions.iter().map(|region| (region.name.as_str(), region.x, region.y)).collect();
    // A Hold with no dry Cell is no Region.
    assert_eq!(places, vec![("West Hold", 1.25, 0.75), ("The East", 11.0, 0.5)]);
}

#[test]
fn a_later_set_shows_the_name_of_a_hold_it_redraws_only_once() {
    let holds = [hold("AHold", "West Hold", &[[0.5, 0.5]])];
    let mut seen = HashSet::new();
    let mut first = Locations { regions: super::holds(&holds, &[(0, 0)], &[], &[]), ..Locations::default() };
    let mut second = Locations { regions: super::holds(&holds, &[(0, 0), (1, 0)], &[], &[]), ..Locations::default() };
    drop_earlier(&mut first, &mut seen);
    drop_earlier(&mut second, &mut seen);

    assert!(!first.regions[0].continues);
    assert!(second.regions[0].continues);
    assert_eq!(second.regions[0].cells, vec![(0, 0), (1, 0)]);
}
