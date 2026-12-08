use std::path::PathBuf;

use super::*;
use crate::write::bsa;

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn written(name: &str, bytes: Vec<u8>) -> Temp {
    let path = std::env::temp_dir().join(format!("tes5-{}-{name}.bsa", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    Temp(path)
}

const FILES: [(&str, &[u8]); 3] = [
    ("meshes\\clutter\\bucket01.nif", b"a bucket"),
    ("meshes\\clutter\\Basket01.nif", b"a basket, written a few times over: basket basket basket"),
    ("textures\\landscape\\dirt02.dds", b"dirt"),
];

#[test]
fn reads_every_kind_of_archive() {
    for version in [104, 105] {
        for compressed in [false, true] {
            for embedded in [false, true] {
                let file = written(&format!("{version}-{compressed}-{embedded}"), bsa(version, &FILES, compressed, embedded));
                let archive = Archive::open(&file.0).unwrap();
                for (path, data) in FILES {
                    assert_eq!(archive.read(path).unwrap().as_deref(), Some(data), "{path} in {version} {compressed} {embedded}");
                }
                assert_eq!(archive.files().count(), 3);
            }
        }
    }
}

#[test]
fn finds_files_whatever_their_case_and_slashes() {
    let file = written("case", bsa(105, &FILES, true, false));
    let archive = Archive::open(&file.0).unwrap();
    assert!(archive.contains("Meshes/Clutter/BASKET01.nif"));
    assert!(archive.read("\\textures\\landscape\\DIRT02.dds").unwrap().is_some());
    assert_eq!(archive.read("meshes\\missing.nif").unwrap(), None);
    assert_eq!(archive.path(), file.0.as_path());
}

#[test]
fn refuses_what_is_not_a_skyrim_archive() {
    let mut bytes = bsa(105, &FILES, false, false);
    bytes[4] = 103;
    let file = written("oblivion", bytes);
    assert!(Archive::open(&file.0).err().unwrap().to_string().contains("103"));

    let file = written("text", b"plain text, not an archive at all, and long enough".to_vec());
    assert!(Archive::open(&file.0).is_err());
}

#[test]
fn reports_damaged_data() {
    let mut bytes = bsa(105, &FILES[..1], true, false);
    // Break the mark that starts the LZ4 frame.
    let frame = bytes.windows(4).position(|window| window == [0x04, 0x22, 0x4D, 0x18]).unwrap();
    bytes[frame] ^= 0xFF;
    let file = written("damaged", bytes);
    let archive = Archive::open(&file.0).unwrap();
    assert!(archive.read(FILES[0].0).is_err());
}
