//! glTF 2.0 / GLB model loading.
//!
//! Supports triangle meshes, node transforms, base colour factor and an
//! embedded base-colour texture (GLB or glTF with data URIs/buffers).
//! Skinning, animations, PBR maps and external texture files are ignored.

use crate::mesh::{MeshData, Vertex};
use glam::{Mat4, Vec3, Vec4};

/// One drawable piece of a model, in model space.
pub struct ModelPart {
    pub mesh: MeshData,
    pub color: Vec4,
    /// Encoded PNG/JPEG bytes of the base colour texture, if any.
    pub image: Option<Vec<u8>>,
    /// Index into the image list shared by all parts, for deduplication.
    pub image_id: Option<usize>,
    /// Node transform relative to the model root.
    pub transform: Mat4,
}

/// Parse a `.glb` (or self-contained `.gltf`) file from memory.
pub fn parse_gltf(bytes: &[u8]) -> Result<Vec<ModelPart>, String> {
    let gltf = gltf::Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
    let buffers = gltf::import_buffers(&gltf.document, None, gltf.blob.clone()).map_err(|e| e.to_string())?;
    let mut parts = Vec::new();
    let scene = gltf.document.default_scene().or_else(|| gltf.document.scenes().next()).ok_or("model has no scene")?;
    for node in scene.nodes() {
        visit(&node, Mat4::IDENTITY, &buffers, &mut parts);
    }
    if parts.is_empty() {
        return Err("model contains no triangle meshes".into());
    }
    Ok(parts)
}

fn visit(node: &gltf::Node, parent: Mat4, buffers: &[gltf::buffer::Data], out: &mut Vec<ModelPart>) {
    let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = prim.reader(|b| Some(&buffers[b.index()].0[..]));
            let Some(positions) = reader.read_positions() else { continue };
            let positions: Vec<[f32; 3]> = positions.collect();
            let normals: Option<Vec<[f32; 3]>> = reader.read_normals().map(|n| n.collect());
            let uvs: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
            let indices: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..positions.len() as u32).collect(),
            };

            let mut data = MeshData::default();
            let valid = |i: u32| (i as usize) < positions.len();
            if normals.is_some() {
                data.vertices = positions
                    .iter()
                    .enumerate()
                    .map(|(i, p)| Vertex {
                        position: *p,
                        normal: normals.as_ref().unwrap().get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                        uv: uvs.as_ref().and_then(|u| u.get(i).copied()).unwrap_or([0.0; 2]),
                    })
                    .collect();
                data.indices = indices.chunks_exact(3).filter(|t| t.iter().all(|&i| valid(i))).flatten().copied().collect();
            } else {
                // No normals in the file: un-index and use flat face normals.
                for tri in indices.chunks_exact(3).filter(|t| t.iter().all(|&i| valid(i))) {
                    let p: Vec<Vec3> = tri.iter().map(|&i| Vec3::from(positions[i as usize])).collect();
                    let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                    for &i in tri {
                        data.indices.push(data.vertices.len() as u32);
                        data.vertices.push(Vertex {
                            position: positions[i as usize],
                            normal: n.to_array(),
                            uv: uvs.as_ref().and_then(|u| u.get(i as usize).copied()).unwrap_or([0.0; 2]),
                        });
                    }
                }
            }
            if data.indices.is_empty() {
                continue;
            }

            let pbr = prim.material().pbr_metallic_roughness();
            let color = Vec4::from(pbr.base_color_factor());
            let (mut image, mut image_id) = (None, None);
            if let Some(info) = pbr.base_color_texture() {
                let img = info.texture().source();
                image_id = Some(img.index());
                if let gltf::image::Source::View { view, .. } = img.source() {
                    let buf = &buffers[view.buffer().index()].0;
                    image = buf.get(view.offset()..view.offset() + view.length()).map(|s| s.to_vec());
                }
            }
            out.push(ModelPart { mesh: data, color, image, image_id, transform });
        }
    }
    for child in node.children() {
        visit(&child, transform, buffers, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal GLB: one triangle, optional normals, node translated by (1,2,3).
    fn triangle_glb(with_normals: bool) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let positions: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for p in positions {
            for v in p {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        let mut views = vec![r#"{"buffer":0,"byteOffset":0,"byteLength":36}"#.to_string()];
        let mut accessors = vec![r#"{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}"#.to_string()];
        let mut attrs = r#""POSITION":0"#.to_string();
        if with_normals {
            for _ in 0..3 {
                for v in [0.0f32, 0.0, 1.0] {
                    bin.extend_from_slice(&v.to_le_bytes());
                }
            }
            views.push(r#"{"buffer":0,"byteOffset":36,"byteLength":36}"#.into());
            accessors.push(r#"{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}"#.into());
            attrs.push_str(r#","NORMAL":1"#);
        }
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"mesh":0,"translation":[1,2,3]}}],
            "meshes":[{{"primitives":[{{"attributes":{{{attrs}}},"material":0}}]}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[0.5,0.25,1,1]}}}}],
            "buffers":[{{"byteLength":{blen}}}],
            "bufferViews":[{views}],"accessors":[{accessors}]}}"#,
            blen = bin.len(),
            views = views.join(","),
            accessors = accessors.join(","),
        );
        let mut json = json.into_bytes();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let total = 12 + 8 + json.len() + 8 + bin.len();
        let mut out = Vec::new();
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn loads_triangle_with_transform_and_color() {
        let parts = parse_gltf(&triangle_glb(true)).unwrap();
        assert_eq!(parts.len(), 1);
        let p = &parts[0];
        assert_eq!(p.mesh.vertices.len(), 3);
        assert_eq!(p.mesh.indices, vec![0, 1, 2]);
        assert_eq!(p.mesh.vertices[0].normal, [0.0, 0.0, 1.0]);
        assert_eq!(p.color, Vec4::new(0.5, 0.25, 1.0, 1.0));
        assert_eq!(p.transform.transform_point3(Vec3::ZERO), Vec3::new(1.0, 2.0, 3.0));
        assert!(p.image.is_none());
    }

    #[test]
    fn generates_flat_normals_when_missing() {
        let parts = parse_gltf(&triangle_glb(false)).unwrap();
        let v = &parts[0].mesh.vertices;
        assert!(v.iter().all(|v| v.normal == [0.0, 0.0, 1.0]));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_gltf(b"not a model").is_err());
    }
}
