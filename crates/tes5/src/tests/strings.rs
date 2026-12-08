use super::*;
use crate::write::strings;

#[test]
fn reads_names() {
    let parsed = Strings::from_bytes(&strings(Kind::Plain, &[(1, "Whiterun"), (7, "Riften")]), Kind::Plain).unwrap();
    assert_eq!(parsed.get(1), Some(b"Whiterun".as_slice()));
    assert_eq!(parsed.get(7), Some(b"Riften".as_slice()));
    assert_eq!(parsed.get(2), None);
    assert_eq!(parsed.len(), 2);
}

#[test]
fn reads_texts_that_start_with_their_length() {
    let parsed = Strings::from_bytes(&strings(Kind::Sized, &[(3, "A long description.")]), Kind::Sized).unwrap();
    assert_eq!(parsed.get(3), Some(b"A long description.".as_slice()));
}

#[test]
fn later_files_win() {
    let mut first = Strings::from_bytes(&strings(Kind::Plain, &[(1, "Old"), (2, "Kept")]), Kind::Plain).unwrap();
    first.extend(Strings::from_bytes(&strings(Kind::Plain, &[(1, "New")]), Kind::Plain).unwrap());
    assert_eq!(first.get(1), Some(b"New".as_slice()));
    assert_eq!(first.get(2), Some(b"Kept".as_slice()));
}

#[test]
fn refuses_an_offset_past_the_text() {
    let mut bytes = strings(Kind::Plain, &[(1, "Solitude")]);
    bytes[12..16].copy_from_slice(&100u32.to_le_bytes());
    assert!(Strings::from_bytes(&bytes, Kind::Plain).is_err());
}

#[test]
fn knows_the_kind_from_the_extension() {
    assert_eq!(Kind::of("Skyrim_English.STRINGS"), Some(Kind::Plain));
    assert_eq!(Kind::of("skyrim_english.dlstrings"), Some(Kind::Sized));
    assert_eq!(Kind::of("skyrim_english.ILSTRINGS"), Some(Kind::Sized));
    assert_eq!(Kind::of("skyrim.esm"), None);
    assert_eq!(file_name("Skyrim.esm", "English", "STRINGS"), "strings\\skyrim_english.strings");
}

#[test]
fn reads_from_a_file() {
    let dir = std::env::temp_dir().join(format!("tes5-strings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Mod_english.ILSTRINGS");
    std::fs::write(&path, strings(Kind::Sized, &[(9, "Note")])).unwrap();
    assert_eq!(Strings::from_path(&path).unwrap().get(9), Some(b"Note".as_slice()));
    assert!(Strings::from_path(&dir.join("Mod.esp")).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
