use super::*;
use tes3::write::TempDir;
use tes5::plugin::LOCALIZED;
use tes5::strings::Kind;
use tes5::write::{dds_rgba, field, group, plugin, record, strings, text};

const TAMRIEL: u32 = 0x3c;
const WHITERUN: u32 = 0x1a26f;
const BLACKREACH: u32 = 0x16bb4;

fn label(id: u32) -> [u8; 4] {
    id.to_le_bytes()
}

/// Flat landscape at `height`.
fn heights(height: f32) -> Vec<u8> {
    [(height / 8.0).to_le_bytes().as_slice(), &[0; VERTS * VERTS], &[0; 3]].concat()
}

fn texture_header(texture: u32, quarter: u8, layer: u16) -> Vec<u8> {
    [texture.to_le_bytes().as_slice(), &[quarter, 0], &layer.to_le_bytes()].concat()
}

/// A layer showing everywhere in its quarter.
fn full_layer(texture: u32, quarter: u8) -> Vec<Vec<u8>> {
    let opacity: Vec<u8> = (0..(QUARTER_VERTS * QUARTER_VERTS) as u16)
        .flat_map(|at| [at.to_le_bytes().as_slice(), &[0, 0], &1f32.to_le_bytes()].concat())
        .collect();
    vec![field(b"ATXT", &texture_header(texture, quarter, 0)), field(b"VTXT", &opacity)]
}

fn reference(id: u32, flags: u32, base: u32, position: [f32; 3]) -> Vec<u8> {
    let data: Vec<u8> = position.iter().chain(&[0.0; 3]).flat_map(|v| v.to_le_bytes()).collect();
    record(b"REFR", flags, id, &[field(b"NAME", &base.to_le_bytes()), field(b"DATA", &data)])
}

/// An exterior Cell of a World with what lies in it.
fn cell(id: u32, grid: Grid, extra: &[Vec<u8>], contents: &[Vec<u8>]) -> Vec<u8> {
    let mut fields = vec![field(b"XCLC", &[grid.0.to_le_bytes(), grid.1.to_le_bytes(), [0; 4]].concat())];
    fields.extend_from_slice(extra);
    [record(b"CELL", 0, id, &fields), group(label(id), 6, &[group(label(id), 9, contents)])].concat()
}

fn world(id: u32, name: &str, water: Option<f32>, cells: &[Vec<u8>]) -> Vec<u8> {
    let mut fields = vec![text(b"EDID", name)];
    if let Some(water) = water {
        fields.push(field(b"DNAM", &[(-27000f32).to_le_bytes(), water.to_le_bytes()].concat()));
    }
    [record(b"WRLD", 0, id, &fields), group(label(id), 1, &[group([0; 4], 4, &[group([0; 4], 5, cells)])])].concat()
}

fn land(id: u32, height: f32, textures: &[Vec<u8>]) -> Vec<u8> {
    let mut fields = vec![field(b"VHGT", &heights(height))];
    fields.extend_from_slice(textures);
    record(b"LAND", 0, id, &fields)
}

fn save(dir: &TempDir, name: &str, masters: &[&str], groups: &[Vec<u8>]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, plugin(0, masters, groups)).unwrap();
    path
}

fn save_texture(dir: &TempDir, name: &str, color: [u8; 3]) {
    // `name` is a path as the game writes it, with backslashes: made into folders here.
    let path = name.split('\\').fold(dir.join("textures"), |path, part| path.join(part));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let pixels: Vec<u8> = (0..16).flat_map(|_| [color[0], color[1], color[2], 255]).collect();
    fs::write(path, dds_rgba(4, 4, &pixels)).unwrap();
}

/// `base.esm`: red and green landscape textures; Tamriel with water at -100 and two Cells,
/// 0,0 at 1000 with its own water at 2000 and 1,0 at -500 with a placeholder water height;
/// Whiterun, an Overlay World, with its own landscape for 1,0; Blackreach with landscape at
/// 2,0. A rock is placed in Tamriel, another there is initially disabled, a third is in
/// Blackreach.
fn base(dir: &TempDir) -> PathBuf {
    save_texture(dir, "landscape\\red.dds", [200, 0, 0]);
    save_texture(dir, "landscape\\green.dds", [0, 200, 0]);
    save_texture(dir, "landscape\\dirt02.dds", [0, 0, 200]);
    let rock = |id: u32, x: f32| reference(id, 0, 0x100, [x, 100.0, 0.0]);
    let tamriel_00 = {
        let mut textures = vec![field(b"BTXT", &texture_header(0x10, 0, 0)), field(b"BTXT", &texture_header(0x10, 2, 0))];
        textures.extend(full_layer(0x11, 2));
        land(0x31, 1000.0, &textures)
    };
    let tamriel = world(TAMRIEL, "Tamriel", Some(-100.0), &[
        cell(0x30, (0, 0), &[field(b"XCLW", &2000f32.to_le_bytes())], &[tamriel_00, rock(0x200, 50.0), reference(0x201, INITIALLY_DISABLED, 0x100, [60.0, 0.0, 0.0])]),
        cell(0x40, (1, 0), &[field(b"XCLW", &f32::MAX.to_le_bytes())], &[land(0x41, -500.0, &[])]),
    ]);
    let whiterun = world(WHITERUN, "WhiterunWorld", Some(5000.0), &[cell(0x50, (1, 0), &[field(b"XCLW", &9000f32.to_le_bytes())], &[land(0x51, 700.0, &[])])]);
    let blackreach = world(BLACKREACH, "Blackreach", Some(0.0), &[cell(0x60, (2, 0), &[], &[land(0x61, 0.0, &[]), rock(0x202, 9000.0)])]);
    save(
        dir,
        "base.esm",
        &[],
        &[
            group(*b"TXST", 0, &[record(b"TXST", 0, 0x20, &[text(b"TX00", "Landscape\\Red.dds")]), record(b"TXST", 0, 0x21, &[text(b"TX00", "landscape/green.dds")])]),
            group(*b"LTEX", 0, &[record(b"LTEX", 0, 0x10, &[field(b"TNAM", &0x20u32.to_le_bytes())]), record(b"LTEX", 0, 0x11, &[field(b"TNAM", &0x21u32.to_le_bytes())])]),
            group(*b"STAT", 0, &[record(b"STAT", 0, 0x100, &[text(b"EDID", "Rock"), text(b"MODL", "Rocks\\Rock01.nif")])]),
            group(*b"WRLD", 0, &[tamriel, whiterun, blackreach]),
        ],
    )
}

fn load_from(dir: &TempDir, plugins: &[PathBuf]) -> Loaded {
    let assets = Assets::new(vec![dir.path().to_path_buf()]);
    load(plugins, "tamriel", &["WhiterunWorld".to_string()], &assets, 64).unwrap()
}

#[test]
fn paints_the_base_texture_of_each_quarter_and_the_layers_over_it() {
    let dir = TempDir::new();
    let loaded = load_from(&dir, &[base(&dir)]);
    assert!(loaded.land.missing_textures.is_empty());
    let n = 8;
    let (colors, heights) = loaded.land.paint((0, 0), n);
    assert!(heights.iter().all(|&height| height == 1000.0));
    // Rows run from the north: the south-west quarter is red, the south-east one has no texture
    // and shows the game's default, the north-west one is red under a green layer.
    let at = |x: usize, y: usize| colors[y * n + x];
    assert_eq!(at(1, 6), [200.0, 0.0, 0.0]);
    assert_eq!(at(6, 6), [0.0, 0.0, 200.0]);
    assert_eq!(at(1, 1), [0.0, 200.0, 0.0]);
}

#[test]
fn takes_the_landscape_of_overlay_worlds_and_leaves_other_worlds_out() {
    let dir = TempDir::new();
    let loaded = load_from(&dir, &[base(&dir)]);
    assert_eq!(loaded.land.cells(), vec![(0, 0), (1, 0)]);
    let (_, heights) = loaded.land.paint((1, 0), 4);
    assert!(heights.iter().all(|&height| height == 700.0));
    // The rock of Blackreach and the one that is initially disabled are not placed.
    let meshes: Vec<_> = loaded.placements.iter().map(|placement| (placement.mesh.as_str(), placement.position)).collect();
    assert_eq!(meshes, vec![("rocks\\rock01.nif", [50.0, 100.0, 0.0])]);
}

#[test]
fn water_lies_at_the_height_of_the_cell_or_of_the_world() {
    let dir = TempDir::new();
    let loaded = load_from(&dir, &[base(&dir)]);
    assert_eq!(loaded.land.water_level((0, 0)), Some(2000.0));
    // A placeholder height, and the water of an Overlay World, give way to the World's own.
    assert_eq!(loaded.land.water_level((1, 0)), Some(-100.0));
}

#[test]
fn a_later_plugin_moves_deletes_and_adds_through_the_ids_of_its_masters() {
    let dir = TempDir::new();
    let base = base(&dir);
    // The mod knows base.esm as its master 0; its own records carry index 1.
    let own = |id: u32| 0x0100_0000 | id;
    let tamriel = world(TAMRIEL, "Tamriel", None, &[
        cell(0x30, (0, 0), &[], &[reference(0x200, 0, 0x100, [70.0, 100.0, 0.0]), reference(own(0x200), 0, own(0x100), [10.0, 0.0, 0.0])]),
        cell(0x40, (1, 0), &[], &[record(b"LAND", DELETED, 0x41, &[])]),
    ]);
    let patch = save(
        &dir,
        "mod.esp",
        &["base.esm"],
        &[
            group(*b"STAT", 0, &[record(b"STAT", 0, own(0x100), &[text(b"MODL", "Trees\\Pine.nif")])]),
            group(*b"WRLD", 0, &[tamriel]),
        ],
    );
    let loaded = load_from(&dir, &[base, patch]);
    let meshes: Vec<_> = loaded.placements.iter().map(|placement| (placement.mesh.as_str(), placement.position[0])).collect();
    assert_eq!(meshes, vec![("trees\\pine.nif", 10.0), ("rocks\\rock01.nif", 70.0)]);
    // Deleting Tamriel's own landscape of 1,0 leaves that of the Overlay World.
    assert_eq!(loaded.land.cells(), vec![(0, 0), (1, 0)]);
}

#[test]
fn the_cells_with_a_navmesh_bound_where_a_player_walks_and_the_far_land_can_be_left_out() {
    let dir = TempDir::new();
    // Navmeshes in 0,0 and 4,4 under the sea, and one deleted at 6,6; the navmesh of the
    // Overlay World does not count. Within them an island at 1,1 and a coast at 3,3 and 4,3
    // reaching the edge, with the sea floor at 2,2 and 4,4 along it; land at 5,5 is beyond.
    let navmesh = |id: u32, flags: u32| record(b"NAVM", flags, id, &[field(b"NVNM", &[1, 2, 3])]);
    let tamriel = world(TAMRIEL, "Tamriel", Some(0.0), &[
        cell(0x30, (0, 0), &[], &[land(0x31, -500.0, &[]), navmesh(0x32, 0)]),
        cell(0x33, (1, 1), &[], &[land(0x34, 100.0, &[])]),
        cell(0x35, (2, 2), &[], &[land(0x36, -500.0, &[])]),
        cell(0x37, (3, 3), &[], &[land(0x38, 100.0, &[])]),
        cell(0x39, (4, 3), &[], &[land(0x3a, 100.0, &[])]),
        cell(0x3b, (4, 4), &[], &[land(0x3c, -500.0, &[]), navmesh(0x3d, 0)]),
        cell(0x3e, (5, 5), &[], &[land(0x3f, 100.0, &[])]),
        cell(0x40, (6, 6), &[], &[navmesh(0x41, DELETED)]),
    ]);
    let whiterun = world(WHITERUN, "WhiterunWorld", None, &[cell(0x50, (7, 7), &[], &[navmesh(0x51, 0)])]);
    let path = save(&dir, "navmesh.esm", &[], &[group(*b"WRLD", 0, &[tamriel, whiterun])]);
    let mut loaded = load_from(&dir, &[path]);
    assert_eq!(loaded.navmesh_bounds, Some([0, 0, 4, 4]));
    loaded.land.keep_within(loaded.navmesh_bounds.unwrap());
    assert_eq!(loaded.land.cells(), vec![(0, 0), (1, 1)]);
}

#[test]
fn a_world_no_plugin_defines_is_an_error() {
    let dir = TempDir::new();
    let assets = Assets::new(vec![dir.path().to_path_buf()]);
    let error = load(&[base(&dir)], "Skyrim", &[], &assets, 64).err().unwrap();
    assert!(error.to_string().contains("Skyrim"));
}

#[test]
fn skirts_that_fade_out_entirely_are_not_drawn() {
    assert!(faded_out(&[[1.0, 1.0, 1.0, 0.0], [0.5, 0.5, 0.5, 0.01]]));
    assert!(!faded_out(&[[1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 1.0, 1.0]]));
    assert!(!faded_out(&[]));
}

/// A reference with fields of its own besides its base and position.
fn placed(id: u32, flags: u32, position: [f32; 3], extra: &[Vec<u8>]) -> Vec<u8> {
    let data: Vec<u8> = position.iter().chain(&[0.0; 3]).flat_map(|v| v.to_le_bytes()).collect();
    let mut fields = vec![field(b"NAME", &0x100u32.to_le_bytes())];
    fields.extend_from_slice(extra);
    fields.push(field(b"DATA", &data));
    record(b"REFR", flags, id, &fields)
}

/// A door to the door `other`.
fn teleport(other: u32) -> Vec<u8> {
    teleport_to(other, [0.0; 3])
}

/// A door to the door `other` that brings the player to `arrival`.
fn teleport_to(other: u32, arrival: [f32; 3]) -> Vec<u8> {
    let position: Vec<u8> = arrival.iter().flat_map(|value| value.to_le_bytes()).collect();
    field(b"XTEL", &[other.to_le_bytes().as_slice(), &position, &[0; 16]].concat())
}

/// A map marker of type `kind`, named by string `name`.
fn map_marker(name: u32, kind: u16) -> Vec<Vec<u8>> {
    vec![field(b"XMRK", &[]), field(b"FNAM", &[1]), field(b"FULL", &name.to_le_bytes()), field(b"TNAM", &kind.to_le_bytes())]
}

fn enabled_with(parent: u32, opposite: bool) -> Vec<u8> {
    field(b"XESP", &[parent.to_le_bytes(), u32::from(opposite).to_le_bytes()].concat())
}

fn named_world(id: u32, editor_id: &str, name: u32, cells: &[Vec<u8>]) -> Vec<u8> {
    let fields = [text(b"EDID", editor_id), field(b"FULL", &name.to_le_bytes())];
    [record(b"WRLD", 0, id, &fields), group(label(id), 1, &[group([0; 4], 4, &[group([0; 4], 5, cells)])])].concat()
}

/// `places.esm`, a localized plugin: Tamriel with map markers and doors into an interior, into
/// the Overlay World Whiterun and into Blackreach.
fn places(dir: &TempDir) -> PathBuf {
    let english = [(1, "Skyrim"), (2, "Whiterun"), (3, "Blackreach"), (4, "Dragonsreach"), (5, "Riverwood"), (8, "Hidden"), (9, "Camp"), (10, "Chained"), (11, "Chained Away")];
    let russian = [(1, "Скайрим"), (2, "Вайтран"), (3, "Черный Предел"), (4, "Драконий Предел"), (5, "Ривервуд"), (7, "Тайник"), (8, "Скрытое"), (9, "Лагерь")];
    fs::create_dir_all(dir.join("strings")).unwrap();
    fs::write(dir.join("strings/places_english.strings"), strings(Kind::Plain, &english)).unwrap();
    fs::write(dir.join("strings/places_russian.strings"), strings(Kind::Plain, &russian)).unwrap();

    let at = |x: f32| [x * CELL_SIZE, 0.0, 0.0];
    let tamriel = named_world(TAMRIEL, "Tamriel", 1, &[cell(0x30, (0, 0), &[], &[
        placed(0x400, 0, at(0.1), &[teleport(0x700)]),
        placed(0x401, 0, at(0.2), &[teleport(0x600)]),
        placed(0x402, 0, at(0.3), &[teleport_to(0x601, [2.0 * CELL_SIZE, 64.0, 0.0])]),
        placed(0x410, 0, at(0.5), &map_marker(5, 3)),
        placed(0x411, 0, at(0.6), &map_marker(7, 4)),
        placed(0x412, INITIALLY_DISABLED, at(0.7), &map_marker(8, 4)),
        placed(0x413, 0, at(0.8), &[map_marker(8, 4), vec![enabled_with(0x414, false)]].concat()),
        placed(0x414, INITIALLY_DISABLED, at(0.9), &[]),
        placed(0x415, 0, at(0.9), &[map_marker(9, 4), vec![enabled_with(0x414, true)]].concat()),
        // Enabled with references that are themselves enabled with 0x414, whatever their own
        // flags say; one of them stands in an interior.
        placed(0x416, 0, at(0.9), &[map_marker(10, 4), vec![enabled_with(0x417, false)]].concat()),
        placed(0x417, INITIALLY_DISABLED, at(0.9), &[enabled_with(0x414, true)]),
        placed(0x418, 0, at(0.9), &[map_marker(11, 4), vec![enabled_with(0x701, false)]].concat()),
    ])]);
    let whiterun = named_world(WHITERUN, "WhiterunWorld", 2, &[cell(0x50, (1, 0), &[], &[placed(0x600, 0, at(1.0), &[teleport(0x401)])])]);
    let blackreach = named_world(BLACKREACH, "Blackreach", 3, &[cell(0x60, (2, 0), &[], &[placed(0x601, 0, at(2.0), &[teleport(0x402)])])]);
    let dragonsreach = [
        record(b"CELL", 0, 0x70, &[field(b"FULL", &4u32.to_le_bytes())]),
        group(label(0x70), 6, &[group(label(0x70), 9, &[placed(0x700, 0, [0.0; 3], &[teleport(0x400)]), placed(0x701, 0, [0.0; 3], &[enabled_with(0x414, false)])])]),
    ]
    .concat();
    let path = dir.join("places.esm");
    let groups = [
        group(*b"STAT", 0, &[record(b"STAT", 0, 0x100, &[text(b"MODL", "Marker.nif")])]),
        group(*b"WRLD", 0, &[tamriel, whiterun, blackreach]),
        group(*b"CELL", 0, &[group([0; 4], 2, &[group([0; 4], 3, &[dragonsreach])])]),
    ];
    fs::write(&path, plugin(LOCALIZED, &[], &groups)).unwrap();
    path
}

#[test]
fn map_markers_are_read_with_their_names_from_the_strings_files() {
    let dir = TempDir::new();
    let loaded = load_from(&dir, &[places(&dir)]);
    let mut markers: Vec<_> = loaded.markers.iter().map(|marker| (marker.names.en.as_str(), marker.names.ru.as_deref(), marker.kind)).collect();
    markers.sort();
    // A name only the Russian strings have is the English one too. The initially disabled
    // marker and the one enabled with it are left out; the one enabled when it is not is kept.
    // Enable parents are followed up their chain.
    assert_eq!(markers, vec![("Camp", Some("Лагерь"), 4), ("Chained", None, 4), ("Riverwood", Some("Ривервуд"), 3), ("Тайник", None, 4)]);
}

#[test]
fn doors_lead_into_interiors_and_other_worlds_but_not_into_overlay_worlds() {
    let dir = TempDir::new();
    let loaded = load_from(&dir, &[places(&dir)]);
    let mut doors: Vec<_> = loaded.doors.iter().map(|door| (door.names.en.as_str(), door.names.ru.as_deref(), door.position[0] / CELL_SIZE, door.to.clone())).collect();
    doors.sort_by(|a, b| a.0.cmp(b.0));
    // A door into another World says which, by its editor ID, and where it brings the player.
    let into_blackreach = Some(("blackreach".to_string(), [2.0 * CELL_SIZE, 64.0, 0.0]));
    assert_eq!(doors, vec![("Blackreach", Some("Черный Предел"), 0.3, into_blackreach), ("Dragonsreach", Some("Драконий Предел"), 0.1, None)]);
    assert_eq!(loaded.name, Some(Names { en: "Skyrim".to_string(), ru: Some("Скайрим".to_string()) }));
}

fn location(id: u32, editor_id: &str, name: &str, extra: &[Vec<u8>]) -> Vec<u8> {
    let mut fields = vec![text(b"EDID", editor_id), text(b"FULL", name)];
    fields.extend_from_slice(extra);
    record(b"LCTN", 0, id, &fields)
}

#[test]
fn holds_are_the_locations_with_the_hold_keyword_with_the_places_whose_location_chain_reaches_them() {
    let dir = TempDir::new();
    let at = |x: f32| [x * CELL_SIZE, 0.0, 0.0];
    let tamriel = world(TAMRIEL, "Tamriel", None, &[
        cell(0x30, (3, 0), &[], &[placed(0x420, 0, at(3.25), &[])]),
        cell(0x31, (5, 0), &[field(b"XLCN", &0x912u32.to_le_bytes())], &[]),
        cell(0x32, (7, 0), &[field(b"XLCN", &0x920u32.to_le_bytes())], &[]),
    ]);
    let groups = [
        group(*b"KYWD", 0, &[record(b"KYWD", 0, 0x900, &[text(b"EDID", "LocTypeHold")])]),
        group(*b"LCTN", 0, &[
            location(0x910, "WhiterunHoldLocation", "Whiterun Hold", &[field(b"KWDA", &0x900u32.to_le_bytes())]),
            location(0x911, "WhiterunLocation", "Whiterun", &[field(b"PNAM", &0x910u32.to_le_bytes()), field(b"MNAM", &0x420u32.to_le_bytes())]),
            location(0x912, "BarrowLocation", "Barrow", &[field(b"PNAM", &0x911u32.to_le_bytes())]),
            // Outside every Hold, and a Hold with no place in the World.
            location(0x920, "SovngardeLocation", "Sovngarde", &[]),
            location(0x930, "EmptyHoldLocation", "Empty Hold", &[field(b"KWDA", &0x900u32.to_le_bytes())]),
        ]),
        group(*b"REGN", 0, &[
            region(0x940, "BorderRegionSkyrim", TAMRIEL, &[[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]),
            region(0x941, "BorderRegionElsewhere", 0x99, &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]),
        ]),
        group(*b"WRLD", 0, &[tamriel]),
    ];
    let path = dir.join("holds.esm");
    fs::write(&path, plugin(0, &[], &groups)).unwrap();
    let loaded = load_from(&dir, &[path]);

    assert_eq!(loaded.holds, vec![Hold { editor_id: "WhiterunHoldLocation".into(), names: Names { en: "Whiterun Hold".into(), ru: None }, seeds: vec![[3.25, 0.0], [5.5, 0.5]] }]);
    // Only the regions of the World drawn, in Cells, by their editor IDs in lower case.
    assert_eq!(loaded.areas, HashMap::from([("borderregionskyrim".to_string(), vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]]])]));
}

fn region(id: u32, editor_id: &str, world: u32, points: &[[f32; 2]]) -> Vec<u8> {
    let points: Vec<u8> = points.iter().flatten().flat_map(|value| (value * CELL_SIZE).to_le_bytes()).collect();
    let count = (points.len() as u32 / 8).to_le_bytes();
    record(b"REGN", 0, id, &[text(b"EDID", editor_id), field(b"WNAM", &world.to_le_bytes()), field(b"RPLI", &count), field(b"RPLD", &points)])
}
