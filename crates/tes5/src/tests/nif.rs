use super::*;
use crate::write::{Nif as Writer, Vertices};

fn moved(x: f32, y: f32, z: f32) -> Transform {
    Transform { translation: [x, y, z], ..Transform::IDENTITY }
}

/// A quarter turn about the vertical axis.
fn turned() -> Transform {
    Transform { matrix: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], translation: [0.0; 3] }
}

fn triangle() -> Vertices {
    Vertices {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        colors: vec![[255, 0, 0, 255]; 3],
        triangles: vec![[0, 1, 2]],
    }
}

#[test]
fn reads_a_shape_with_its_texture_and_transparency() {
    let mut nif = Writer::new();
    let set = nif.texture_set(&["textures\\clutter\\bucket.dds", "textures\\clutter\\bucket_n.dds"]);
    let shader = nif.lighting(set, VERTEX_COLORS);
    let alpha = nif.alpha(0x200 | 0x1, 128);
    let shape = nif.tri_shape("Bucket", moved(0.0, 0.0, 10.0), &triangle(), shader, alpha);
    let root = nif.node("BSFadeNode", "Root", 0, moved(100.0, 0.0, 0.0), &[shape], 0);

    let shapes = Nif::from_bytes(&nif.finish(&[root])).unwrap().shapes();
    assert_eq!(shapes.len(), 1);
    let shape = &shapes[0];
    assert_eq!(shape.name, "Bucket");
    assert_eq!(shape.positions, [[100.0, 0.0, 10.0], [101.0, 0.0, 10.0], [100.0, 1.0, 10.0]]);
    assert_eq!(shape.triangles, [[0, 1, 2]]);
    assert_eq!(shape.uvs[2], [0.5, 1.0]);
    assert!((shape.normals[0][2] - 1.0).abs() < 0.01);
    assert_eq!(shape.colors[0], [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(shape.texture.as_deref(), Some("textures\\clutter\\bucket.dds"));
    assert_eq!(shape.cutout, Some(128));
    assert!(shape.blended);
    assert!(!shape.effect);
}

#[test]
fn leaves_out_vertex_colours_the_shader_does_not_use() {
    let mut nif = Writer::new();
    let set = nif.texture_set(&["a.dds"]);
    let shader = nif.lighting(set, 0);
    let shape = nif.tri_shape("Plain", Transform::IDENTITY, &triangle(), shader, -1);
    let shapes = Nif::from_bytes(&nif.finish(&[shape])).unwrap().shapes();
    assert!(shapes[0].colors.is_empty());
    assert_eq!(shapes[0].cutout, None);
}

#[test]
fn combines_the_transforms_of_nested_nodes() {
    let mut nif = Writer::new();
    let shape = nif.tri_shape("Leaf", moved(1.0, 0.0, 0.0), &triangle(), -1, -1);
    let inner = nif.node("NiNode", "Inner", 0, turned(), &[shape], 0);
    let root = nif.node("NiNode", "Root", 0, moved(0.0, 0.0, 5.0), &[inner], 0);
    let shapes = Nif::from_bytes(&nif.finish(&[root])).unwrap().shapes();
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    // Moved one unit along X, then turned a quarter: along Y.
    assert!(close(shapes[0].positions[0], [0.0, 1.0, 5.0]), "{:?}", shapes[0].positions[0]);
    assert!(close(shapes[0].positions[1], [0.0, 2.0, 5.0]), "{:?}", shapes[0].positions[1]);
    assert!(close(shapes[0].normals[0], [0.0, 0.0, 1.0]));
}

#[test]
fn skips_hidden_shapes_markers_and_inactive_versions() {
    let mut nif = Writer::new();
    let hidden = nif.tri_shape("Hidden", Transform::IDENTITY, &triangle(), -1, -1);
    let marker = nif.tri_shape("EditorMarker", Transform::IDENTITY, &triangle(), -1, -1);
    let first = nif.tri_shape("First", Transform::IDENTITY, &triangle(), -1, -1);
    let second = nif.tri_shape("Second", Transform::IDENTITY, &triangle(), -1, -1);
    let switch = nif.node("NiSwitchNode", "Switch", 0, Transform::IDENTITY, &[first, second], 1);
    let hidden_node = nif.node("NiNode", "Off", HIDDEN, Transform::IDENTITY, &[hidden], 0);
    let collision = nif.unknown("bhkCollisionObject", 12);
    let furniture = nif.unknown("BSFurnitureMarkerNode", 6);
    let root = nif.node("BSFadeNode", "Root", 0, Transform::IDENTITY, &[marker, switch, hidden_node, collision, furniture, 99], 0);

    let names: Vec<_> = Nif::from_bytes(&nif.finish(&[root])).unwrap().shapes().into_iter().map(|shape| shape.name).collect();
    assert_eq!(names, ["Second"]);
}

#[test]
fn reads_older_geometry_and_effects() {
    let mut nif = Writer::new();
    let effect = nif.effect("textures\\effects\\glow.dds");
    let glow = nif.old_tri_shape("Glow", Transform::IDENTITY, &triangle(), effect, -1);
    let no_uv = Vertices { uvs: Vec::new(), colors: Vec::new(), ..triangle() };
    let plain = nif.old_tri_shape("Plain", moved(0.0, 0.0, 1.0), &no_uv, -1, -1);
    let root = nif.node("NiNode", "Root", 0, Transform::IDENTITY, &[glow, plain], 0);

    let shapes = Nif::from_bytes(&nif.finish(&[root])).unwrap().shapes();
    assert_eq!(shapes.len(), 2);
    assert!(shapes[0].effect);
    assert_eq!(shapes[0].texture.as_deref(), Some("textures\\effects\\glow.dds"));
    assert_eq!(shapes[0].uvs[1], [1.0, 0.0]);
    assert_eq!(shapes[1].positions[2], [0.0, 1.0, 1.0]);
    assert!(shapes[1].uvs.is_empty());
    assert_eq!(shapes[1].triangles, [[0, 1, 2]]);
}

#[test]
fn survives_a_node_that_holds_itself() {
    let mut nif = Writer::new();
    let root = nif.node("NiNode", "Loop", 0, Transform::IDENTITY, &[0], 0);
    assert!(Nif::from_bytes(&nif.finish(&[root])).unwrap().shapes().is_empty());
}

#[test]
fn refuses_other_versions_and_broken_files() {
    assert!(Nif::from_bytes(b"not a model").is_err());

    let mut nif = Writer::new();
    nif.node("NiNode", "Root", 0, Transform::IDENTITY, &[], 0);
    let bytes = nif.finish(&[0]);

    let mut legendary = bytes.clone();
    let at = bytes.iter().position(|&b| b == b'\n').unwrap() + 1 + 4 + 1 + 4 + 4;
    legendary[at..at + 4].copy_from_slice(&83u32.to_le_bytes());
    assert!(Nif::from_bytes(&legendary).err().unwrap().to_string().contains("83"));

    let cut = &bytes[..bytes.len() - 20];
    assert!(Nif::from_bytes(cut).is_err());
}

#[test]
fn converts_half_precision_numbers() {
    assert_eq!(half(0x3C00), 1.0);
    assert_eq!(half(0x3800), 0.5);
    assert_eq!(half(0xC000), -2.0);
    assert_eq!(half(0x0001), 2f32.powi(-24));
    assert!(half(0x7C00).is_infinite());
    assert!(half(0x7C01).is_nan());
}
