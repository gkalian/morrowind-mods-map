//! The whole build, run on a made-up game as the `build` command runs it.

use super::*;
use crate::fixtures::game;
use serde_json::{json, Value};

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn run(root: &crate::fixtures::TempDir, locations_only: bool, only: &[&str], area: &[i32]) -> Value {
    let only: Vec<String> = only.iter().map(|id| id.to_string()).collect();
    build(&root.path().to_path_buf(), "morrowind", &root.join("out"), locations_only, &only, area).unwrap();
    read(&root.join("out/manifest.json"))
}

fn sets(manifest: &Value) -> Vec<(String, Value)> {
    manifest["sets"].as_array().unwrap().iter().map(|set| (set["id"].as_str().unwrap().to_string(), set["land"].clone())).collect()
}

#[test]
fn builds_tiles_locations_transport_and_the_manifest() {
    let root = game();
    let manifest = run(&root, false, &[], &[]);
    assert_eq!(
        (&manifest["cellSize"], &manifest["minZoom"], &manifest["maxNativeZoom"], &manifest["water"], &manifest["transport"]),
        (&json!(8192), &json!(6), &json!(8), &json!("#344e6e"), &json!("transport/index.json"))
    );
    // In the order of the Game's config; the backdrop has its own zoom and no Locations.
    assert_eq!(sets(&manifest), vec![
        ("tamriel".to_string(), json!([5, 5])),
        ("morrowind".to_string(), json!([0, 0, 0, 1, 1, 0])),
        ("tr".to_string(), json!([2, 0])),
    ]);
    let tamriel = &manifest["sets"][0];
    assert_eq!((&tamriel["maxNativeZoom"], &tamriel["backdropFor"], tamriel.get("locations")), (&json!(7), &json!(["tr"]), None));
    let morrowind = &manifest["sets"][1];
    assert_eq!((&morrowind["locked"], &morrowind["bounds"], &morrowind["locations"]), (&json!(true), &json!([0, 0, 1, 1]), &json!("locations/morrowind.json")));
    assert_eq!(manifest["sets"][2]["version"], "1.0");

    // A Cell is one tile at zoom 8; the levels below are built from it.
    for tile in ["morrowind/8/0/-1.webp", "morrowind/8/1/-1.webp", "morrowind/8/0/-2.webp", "morrowind/7/0/-1.webp", "morrowind/6/0/-1.webp", "tr/8/2/-1.webp", "tamriel/7/2/-3.webp", "tamriel/6/1/-2.webp"] {
        assert!(root.join("out/tiles").join(tile).is_file(), "{tile}");
    }
    assert!(root.join("out/thumbnail.webp").is_file(), "the start screen gets a picture of the Base Set");

    let locations = read(&root.join("out/locations/morrowind.json"));
    assert_eq!(locations["settlements"][0]["name"], "Seyda Neen");
    assert_eq!(locations["settlements"][0]["ru"], "Сейда Нин");
    assert_eq!(locations["entrances"][0]["name"], "Seyda Neen, Census Office");
    assert_eq!(locations["regions"][0]["name"], "Bitter Coast");
    assert_eq!(read(&root.join("out/locations/tr.json"))["settlements"][0]["name"], "Old Ebonheart");
    assert_eq!(read(&root.join("out/transport/index.json"))["sets"], json!(["morrowind", "tr"]));
}

#[test]
fn rebuilds_a_part_and_keeps_the_rest() {
    let root = game();
    run(&root, false, &[], &[]);
    let kept = root.join("out/tiles/morrowind/8/0/-1.webp");
    fs::write(&kept, b"kept").unwrap();

    // Only Tamriel Rebuilt: Morrowind keeps its tiles as they are.
    run(&root, false, &["tr"], &[]);
    assert_eq!(fs::read(&kept).unwrap(), b"kept");
    // Only one Cell of every set: the other tiles of a set rendered anew are gone.
    run(&root, false, &[], &[0, 0, 0, 0]);
    assert_ne!(fs::read(&kept).unwrap(), b"kept");
    assert!(!root.join("out/tiles/morrowind/8/1/-1.webp").exists());
}

#[test]
fn leaves_off_the_map_what_has_no_tiles() {
    let root = game();
    run(&root, false, &[], &[]);
    fs::remove_dir_all(root.join("out/tiles/tr")).unwrap();
    fs::remove_file(root.join("out/tiles/morrowind/8/1/-1.webp")).unwrap();
    // The Locations are written anew; the tiles are what they are.
    let manifest = run(&root, true, &[], &[]);
    assert_eq!(sets(&manifest), vec![("tamriel".to_string(), json!([5, 5])), ("morrowind".to_string(), json!([0, 0, 0, 1]))]);
    assert_eq!((&manifest["sets"][1]["cells"], &manifest["sets"][1]["bounds"]), (&json!(2), &json!([0, 0, 0, 1])));
}

#[test]
fn stops_when_an_archive_or_a_plugin_is_missing() {
    let root = game();
    fs::remove_file(root.join("data/Morrowind.bsa")).unwrap();
    let error = build(&root.path().to_path_buf(), "morrowind", &root.join("out"), false, &[], &[]).unwrap_err();
    assert!(error.to_string().contains("Morrowind.bsa"));
}

#[test]
fn tells_the_extent_of_a_group_of_cells() {
    assert_eq!(bounds_of(&[]), [0, 0, 0, 0]);
    assert_eq!(bounds_of(&[(3, -1), (-2, 4)]), [-2, -1, 3, 4]);
}

#[test]
fn builds_a_replacement_set_as_one_world_with_the_sets_it_replaces() {
    let root = game();
    crate::fixtures::add_overhaul(&root);
    let manifest = run(&root, false, &[], &[]);
    assert_eq!(sets(&manifest)[1], ("morrowind".to_string(), json!([0, 0, 0, 1, 1, 0])), "Morrowind is left as it is");
    let overhaul = &manifest["sets"][3];
    assert_eq!((&overhaul["id"], &overhaul["replaces"], &overhaul["land"]), (&json!("overhaul"), &json!(["morrowind"]), &json!([0, 0, 0, 1, 1, 0, 3, 0])));
    assert_eq!(manifest["sets"][1].get("replaces"), None);
    for tile in ["overhaul/8/0/-1.webp", "overhaul/8/3/-1.webp"] {
        assert!(root.join("out/tiles").join(tile).is_file(), "{tile}");
    }

    // Everything of the world, with English names where the game has them and Russian ones from the plugin.
    let locations = read(&root.join("out/locations/overhaul.json"));
    let settlements: Vec<(&str, &str)> =
        locations["settlements"].as_array().unwrap().iter().map(|s| (s["name"].as_str().unwrap(), s["ru"].as_str().unwrap())).collect();
    assert_eq!(settlements, vec![("Odarnian", "Одарниан"), ("Seyda Neen", "Сейда Нин")]);
    assert_eq!(locations["entrances"][0]["name"], "Seyda Neen, Census Office");
    let regions: Vec<(&str, &str)> =
        locations["regions"].as_array().unwrap().iter().map(|r| (r["name"].as_str().unwrap(), r["ru"].as_str().unwrap())).collect();
    assert_eq!(regions, vec![("Bitter Coast", "Район Горького берега"), ("Когорун", "Когорун")]);
    assert_eq!((locations["renamed"].as_array().unwrap().len(), locations.get("cleared")), (0, None));
    assert_eq!(read(&root.join("out/locations/morrowind.json"))["regions"][0].get("ru"), None);
}
