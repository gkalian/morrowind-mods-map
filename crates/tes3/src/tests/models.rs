use super::*;
use crate::write::{square_model, TempDir};

fn assets_with(name: &str, bytes: Vec<u8>) -> (TempDir, Assets) {
    let data = TempDir::new();
    let path = data.join(format!("meshes\\{name}"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    let assets = Assets::new(vec![data.path().to_path_buf()]);
    (data, assets)
}

#[test]
fn reads_the_visible_surfaces_with_their_texture_and_leaves_out_far_marker_and_collision() {
    let (_data, assets) = assets_with("x\\square.nif", square_model(Some("Tx/Wall.DDS"), true, 10.0, 5.0));
    let shapes = read(&assets, "x\\square.nif").unwrap();

    // The square itself and the near version under the node with levels of detail.
    assert_eq!(shapes.len(), 2);
    for shape in &shapes {
        assert_eq!(shape.texture.as_deref(), Some("tx\\wall.dds"));
        assert!(shape.cutout);
        assert_eq!(shape.triangles, vec![[0, 1, 2], [0, 2, 3]]);
        assert_eq!(shape.uvs.len(), 4);
        assert!(shape.colors.is_empty());
        assert!(shape.positions.iter().all(|position| position.z == 5.0 && position.x.abs() == 10.0));
        assert!(shape.normals.iter().all(|&normal| normal == Vec3::Z));
    }
}

#[test]
fn reads_a_model_without_texture_and_none_for_a_missing_or_broken_file() {
    let (data, assets) = assets_with("plain.nif", square_model(None, false, 1.0, 0.0));
    let shapes = read(&assets, "plain.nif").unwrap();
    assert!(shapes.iter().all(|shape| shape.texture.is_none() && !shape.cutout));

    data.write("meshes\\broken.nif", "not a model");
    assert!(read(&assets, "broken.nif").is_none());
    assert!(read(&assets, "missing.nif").is_none());
}
