use super::*;
use crate::plugin::Plugin;
use crate::write::{field, group, plugin, record, text};

fn with_fields<T>(fields: &[Vec<u8>], read: impl FnOnce(&Fields) -> T) -> T {
    let plugin = Plugin::from_bytes(plugin(0, &[], &[group(*b"TEST", 0, &[record(b"TEST", 0, 1, fields)])])).unwrap();
    let record = plugin.records().next().unwrap().unwrap().record;
    read(&record.fields().unwrap())
}

#[test]
fn reads_the_grid_position_of_a_cell() {
    let data = [(-3i32).to_le_bytes(), 5i32.to_le_bytes(), 0u32.to_le_bytes()].concat();
    assert_eq!(with_fields(&[field(b"XCLC", &data)], cell_grid), Some((-3, 5)));
    assert_eq!(with_fields(&[], cell_grid), None);
}

#[test]
fn decodes_heights_from_steps() {
    let mut steps = vec![0u8; VERTS * VERTS];
    // Each row starts 2 steps above the one before; along a row each sample is 1 step higher.
    for y in 0..VERTS {
        steps[y * VERTS] = if y == 0 { 0 } else { 2 };
        for x in 1..VERTS {
            steps[y * VERTS + x] = 1;
        }
    }
    steps[VERTS + 1] = (-3i8) as u8;
    let data = [10f32.to_le_bytes().as_slice(), &steps, &[0; 3]].concat();
    let land = with_fields(&[field(b"VHGT", &data)], |fields| Land::decode(fields).unwrap());
    let heights = land.heights.unwrap();
    assert_eq!(heights[0][0], 80.0);
    assert_eq!(heights[0][32], (10.0 + 32.0) * 8.0);
    assert_eq!(heights[1][0], 96.0);
    assert_eq!(heights[1][1], (12.0 - 3.0) * 8.0);
    assert_eq!(heights[32][0], (10.0 + 64.0) * 8.0);
    assert!(land.normals.is_none());
}

#[test]
fn decodes_normals_colours_and_texture_layers() {
    let normals: Vec<u8> = (0..VERTS * VERTS).flat_map(|_| [0u8, 0, 127]).collect();
    let mut colors = vec![255u8; VERTS * VERTS * 3];
    colors[(VERTS + 2) * 3] = 10;
    let header = |texture: u32, quarter: u8, layer: u16| [texture.to_le_bytes().as_slice(), &[quarter, 0], &layer.to_le_bytes()].concat();
    let entry = |position: u16, value: f32| [position.to_le_bytes().as_slice(), &[0, 0], &value.to_le_bytes()].concat();
    let opacity = [entry(18, 0.5), entry(500, 1.0)].concat();
    let land = with_fields(
        &[
            field(b"DATA", &0x1fu32.to_le_bytes()),
            field(b"VNML", &normals),
            field(b"VCLR", &colors),
            field(b"BTXT", &header(0x100, 2, 0)),
            field(b"ATXT", &header(0x101, 2, 0)),
            field(b"VTXT", &opacity),
            field(b"ATXT", &header(0x102, 2, 1)),
            field(b"BTXT", &header(0, 3, 0)),
        ],
        |fields| Land::decode(fields).unwrap(),
    );
    assert_eq!(land.normals.unwrap()[5][5], [0, 0, 127]);
    let colors = land.colors.unwrap();
    assert_eq!(colors[1][2], [10, 255, 255]);
    assert_eq!(colors[0][0], [255, 255, 255]);

    let quarter = &land.quarters[2];
    assert_eq!(quarter.base, Some(FormId(0x100)));
    assert_eq!(quarter.layers.len(), 2);
    assert_eq!(quarter.layers[0].texture, FormId(0x101));
    assert_eq!(quarter.layers[0].opacity[1][1], 0.5);
    assert_eq!(quarter.layers[1].opacity[1][1], 0.0);
    assert_eq!(land.quarters[3].base, None);
    assert_eq!(land.quarters[0], Quarter::default());
}

#[test]
fn refuses_a_texture_for_a_fifth_quarter() {
    let data = [1u32.to_le_bytes().as_slice(), &[4, 0, 0, 0]].concat();
    assert!(with_fields(&[field(b"BTXT", &data)], Land::decode).is_err());
}

#[test]
fn decodes_a_worldspace() {
    let point = |x: f32, y: f32| [x.to_le_bytes(), y.to_le_bytes()].concat();
    let world = with_fields(
        &[text(b"EDID", "Sovngarde"), field(b"WNAM", &0x3cu32.to_le_bytes()), field(b"NAM0", &point(-4096.0, -8192.0)), field(b"NAM9", &point(4096.0, 0.0))],
        World::decode,
    );
    assert_eq!(world.editor_id, "Sovngarde");
    assert_eq!(world.parent, Some(FormId(0x3c)));
    assert_eq!(world.bounds, Some(([-4096.0, -8192.0], [4096.0, 0.0])));
}

#[test]
fn decodes_a_map_marker() {
    let data: Vec<u8> = [1.0f32, 2.0, 3.0, 0.0, 0.0, 1.5].iter().flat_map(|v| v.to_le_bytes()).collect();
    let fields = [
        field(b"NAME", &0x10u32.to_le_bytes()),
        field(b"XMRK", &[]),
        field(b"FNAM", &[MARKER_VISIBLE | MARKER_CAN_TRAVEL]),
        field(b"FULL", &0x77u32.to_le_bytes()),
        field(b"TNAM", &[1, 0]),
        field(b"XSCL", &2f32.to_le_bytes()),
        field(b"XESP", &[0x20u32.to_le_bytes(), 1u32.to_le_bytes()].concat()),
        field(b"DATA", &data),
    ];
    let reference = with_fields(&fields, |fields| Reference::decode(fields, true).unwrap());
    assert_eq!(reference.base, FormId(0x10));
    assert_eq!(reference.position, [1.0, 2.0, 3.0]);
    assert_eq!(reference.rotation, [0.0, 0.0, 1.5]);
    assert_eq!(reference.scale, 2.0);
    assert_eq!(reference.parent, Some(EnableParent { reference: FormId(0x20), opposite: true }));
    assert_eq!(reference.marker, Some(MapMarker { name: Some(Name::Id(0x77)), kind: 1, flags: 3 }));
    assert_eq!(reference.teleport, None);

    let inline = [fields[0].clone(), fields[1].clone(), text(b"FULL", "Riverwood")];
    let inline = with_fields(&inline, |fields| Reference::decode(fields, false).unwrap());
    assert_eq!(inline.marker.unwrap().name, Some(Name::Inline(b"Riverwood".to_vec())));
    assert_eq!(inline.scale, 1.0);
}

#[test]
fn decodes_a_door_that_leads_somewhere() {
    let place: Vec<u8> = [5.0f32, 6.0, 7.0, 0.0, 0.0, 3.0].iter().flat_map(|v| v.to_le_bytes()).collect();
    let data = [0x30u32.to_le_bytes().as_slice(), &place, &0u32.to_le_bytes()].concat();
    let reference = with_fields(&[field(b"NAME", &0x11u32.to_le_bytes()), field(b"XTEL", &data)], |fields| Reference::decode(fields, false).unwrap());
    assert_eq!(reference.teleport, Some(Teleport { door: FormId(0x30), position: [5.0, 6.0, 7.0], rotation: [0.0, 0.0, 3.0] }));
    assert!(with_fields(&[], |fields| Reference::decode(fields, false)).is_err());
}

#[test]
fn reads_texture_sets_and_models() {
    let set = with_fields(&[text(b"TX00", "landscape\\dirt02.dds"), text(b"TX01", "landscape\\dirt02_n.dds")], texture_set);
    assert_eq!(set[0], "landscape\\dirt02.dds");
    assert_eq!(set[1], "landscape\\dirt02_n.dds");
    assert_eq!(set[2], "");
    assert_eq!(with_fields(&[text(b"MODL", "clutter\\bucket01.nif")], model).as_deref(), Some("clutter\\bucket01.nif"));
    assert_eq!(with_fields(&[text(b"MODL", "")], model), None);
}
