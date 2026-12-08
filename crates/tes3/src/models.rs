use upstream::nif::glam::{Affine3A, Mat3, Vec3};
use upstream::nif::{NiAVObject, NiGeometry, NiGeometryData, NiKey, NiNode, NiStream, NiType, TextureMap, TextureSource};

use crate::assets::Assets;

/// One visible surface of a model, in the model's own space.
pub struct Shape {
    pub positions: Vec<Vec3>,
    /// Empty when the model has none.
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[f32; 2]>,
    /// Empty when the model has none.
    pub colors: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// The texture file, in lower case with backslashes, as the model names it.
    pub texture: Option<String>,
    /// Whether transparent parts of the texture are holes in the surface.
    pub cutout: bool,
}

/// Reads the visible surfaces of a model by its path under `meshes`, in the model's own space;
/// `None` when the file is missing or broken.
pub fn read(assets: &Assets, mesh: &str) -> Option<Vec<Shape>> {
    let bytes = assets.read(&format!("meshes\\{mesh}"))?;
    let stream = NiStream::from_bytes(&bytes).ok()?;
    let mut shapes = Vec::new();
    for root in &stream.roots {
        walk(&stream, root.key, Affine3A::IDENTITY, None, false, &mut shapes);
    }
    Some(shapes)
}

/// Collects the visible surfaces under one node of a model, moved into the model's own space.
fn walk(stream: &NiStream, key: NiKey, parent: Affine3A, texture: Option<&str>, cutout: bool, out: &mut Vec<Shape>) {
    let Some(object) = stream.objects.get(key) else { return };
    // Collision shapes and particle effects are not part of what the model looks like.
    if matches!(object, NiType::RootCollisionNode(_) | NiType::NiBSParticleNode(_)) {
        return;
    }
    let Ok(av) = <&NiAVObject>::try_from(object) else { return };
    let name = av.name.to_ascii_lowercase();
    if av.app_culled() || name.contains("editormarker") || name.contains("shadow") {
        return;
    }

    let transform = parent * av.transform();
    let mut texture = texture.map(str::to_string);
    let mut cutout = cutout;
    for property in &av.properties {
        match stream.objects.get(property.key) {
            Some(NiType::NiTexturingProperty(texturing)) => {
                if let Some(Some(TextureMap::Map(map))) = texturing.texture_maps.first() {
                    if let Some(source) = stream.get(map.texture) {
                        if let TextureSource::External(file) = &source.source {
                            texture = Some(file.replace('/', "\\").to_ascii_lowercase());
                        }
                    }
                }
            }
            Some(NiType::NiAlphaProperty(alpha)) => cutout = alpha.alpha_testing() || alpha.alpha_blending(),
            _ => {}
        }
    }

    if let Ok(node) = <&NiNode>::try_from(object) {
        let only = match object {
            // Of the versions made for different distances, the first is the detailed one.
            NiType::NiLODNode(_) => Some(0),
            NiType::NiSwitchNode(switch) => Some(switch.active_index),
            _ => None,
        };
        for (index, child) in node.children.iter().enumerate() {
            if only.is_none_or(|only| only == index) {
                walk(stream, child.key, transform, texture.as_deref(), cutout, out);
            }
        }
        return;
    }

    let Ok(geometry) = <&NiGeometry>::try_from(object) else { return };
    let Some(data) = stream.objects.get(geometry.geometry_data.key) else { return };
    let triangles: Vec<[u32; 3]> = match data {
        NiType::NiTriShapeData(data) => data.triangles.iter().map(|t| t.map(u32::from)).collect(),
        NiType::NiTriStripsData(data) => {
            let mut triangles = Vec::new();
            let mut start = 0;
            for &length in &data.strip_lengths {
                let strip = &data.strips[start..start + length as usize];
                start += length as usize;
                for window in strip.windows(3) {
                    triangles.push([u32::from(window[0]), u32::from(window[1]), u32::from(window[2])]);
                }
            }
            triangles
        }
        _ => return,
    };
    let Ok(data) = <&NiGeometryData>::try_from(data) else { return };
    if data.vertices.is_empty() || triangles.is_empty() {
        return;
    }

    let turn = Mat3::from(transform.matrix3);
    out.push(Shape {
        positions: data.vertices.iter().map(|&vertex| transform.transform_point3(vertex)).collect(),
        normals: data.normals.iter().map(|&normal| (turn * normal).normalize_or_zero()).collect(),
        uvs: data.uv_set(0).map(|uvs| uvs.iter().map(|uv| [uv.x, uv.y]).collect()).unwrap_or_default(),
        colors: data.vertex_colors.iter().map(|color| [color.x, color.y, color.z]).collect(),
        triangles,
        texture,
        cutout,
    });
}

#[cfg(test)]
#[path = "tests/models.rs"]
mod tests;
