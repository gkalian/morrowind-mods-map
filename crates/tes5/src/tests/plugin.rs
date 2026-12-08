use super::*;
use crate::write::{field, group, plugin, record, text};

fn cell_label(id: u32) -> [u8; 4] {
    id.to_le_bytes()
}

#[test]
fn reads_the_header() {
    let bytes = plugin(MASTER | LOCALIZED, &["Skyrim.esm", "Update.esm"], &[]);
    let plugin = Plugin::from_bytes(bytes).unwrap();
    assert!(plugin.header.is_master());
    assert!(plugin.header.is_localized());
    assert!(!plugin.header.is_light());
    assert_eq!(plugin.header.masters, ["Skyrim.esm", "Update.esm"]);
    assert_eq!(plugin.records().count(), 0);
}

#[test]
fn refuses_a_file_that_is_not_a_plugin() {
    let error = Plugin::from_bytes(record(b"TES3", 0, 0, &[])).err().unwrap();
    assert!(error.to_string().contains("TES4"));
}

#[test]
fn names_the_file_that_defined_a_record() {
    let bytes = plugin(0, &["Skyrim.esm"], &[]);
    let plugin = Plugin::from_bytes(bytes).unwrap();
    assert_eq!(plugin.header.owner(FormId(0x0001_2345), "Mod.esp"), "Skyrim.esm");
    assert_eq!(plugin.header.owner(FormId(0x0100_0800), "Mod.esp"), "Mod.esp");
    assert_eq!(FormId(0x0100_0800).object(), 0x800);
}

#[test]
fn places_records_in_their_world_and_cell() {
    let world = 0x0000_003C;
    let cell = 0x0000_0D74;
    let bytes = plugin(
        0,
        &[],
        &[
            group(*b"STAT", 0, &[record(b"STAT", 0, 0x100, &[text(b"EDID", "Rock"), text(b"MODL", "rocks\\rock01.nif")])]),
            group(
                *b"WRLD",
                0,
                &[
                    record(b"WRLD", 0, world, &[text(b"EDID", "Tamriel")]),
                    group(
                        cell_label(world),
                        1,
                        &[group(
                            [0, 0, 0, 0],
                            4,
                            &[group(
                                [0, 0, 0, 0],
                                5,
                                &[
                                    record(b"CELL", 0, cell, &[field(b"XCLC", &[0; 12])]),
                                    group(
                                        cell_label(cell),
                                        6,
                                        &[
                                            group(cell_label(cell), 8, &[record(b"REFR", 0, 0x200, &[])]),
                                            group(cell_label(cell), 9, &[record(b"LAND", 0, 0x201, &[])]),
                                        ],
                                    ),
                                ],
                            )],
                        )],
                    ),
                ],
            ),
        ],
    );
    let plugin = Plugin::from_bytes(bytes).unwrap();
    let found: Vec<_> = plugin
        .records()
        .map(|located| {
            let located = located.unwrap();
            (located.record.kind, located.world.map(|id| id.0), located.cell.map(|id| id.0), located.persistent)
        })
        .collect();
    assert_eq!(
        found,
        [
            (*b"STAT", None, None, false),
            (*b"WRLD", None, None, false),
            (*b"CELL", Some(world), None, false),
            (*b"REFR", Some(world), Some(cell), true),
            (*b"LAND", Some(world), Some(cell), false),
        ]
    );

    let only: Vec<_> = plugin.records_of(&[*b"STAT"]).map(|located| located.unwrap().record.kind).collect();
    assert_eq!(only, [*b"STAT"]);
}

#[test]
fn decompresses_fields_and_reads_large_ones() {
    let large = vec![7u8; 70_000];
    let bytes = plugin(
        0,
        &[],
        &[group(
            *b"STAT",
            0,
            &[record(b"STAT", COMPRESSED | DELETED, 0x100, &[text(b"EDID", "Big"), field(b"DATA", &large), field(b"ONAM", &5u32.to_le_bytes())])],
        )],
    );
    let plugin = Plugin::from_bytes(bytes).unwrap();
    let located = plugin.records().next().unwrap().unwrap();
    assert!(located.record.is_deleted());
    let fields = located.record.fields().unwrap();
    assert_eq!(fields.editor_id().as_deref(), Some("Big"));
    assert_eq!(fields.get(b"DATA").unwrap().len(), 70_000);
    assert_eq!(fields.form_id(b"ONAM"), Some(FormId(5)));
    assert_eq!(fields.iter().count(), 3);
}

#[test]
fn reads_text_inline_or_as_an_id() {
    let bytes = plugin(0, &[], &[group(*b"MISC", 0, &[record(b"MISC", 0, 1, &[text(b"FULL", "Coin")])])]);
    let plugin = Plugin::from_bytes(bytes).unwrap();
    let fields = plugin.records().next().unwrap().unwrap().record.fields().unwrap();
    assert_eq!(fields.text(b"FULL", false), Some(Text::Inline(b"Coin")));
    assert_eq!(fields.text(b"FULL", true), Some(Text::Id(u32::from_le_bytes(*b"Coin"))));
    assert_eq!(fields.text(b"DESC", false), None);
}

#[test]
fn reports_a_record_cut_short() {
    let mut bytes = plugin(0, &[], &[group(*b"MISC", 0, &[record(b"MISC", 0, 1, &[text(b"FULL", "Coin")])])]);
    bytes.truncate(bytes.len() - 3);
    let plugin = Plugin::from_bytes(bytes).unwrap();
    assert!(plugin.records().next().unwrap().is_err());
}
