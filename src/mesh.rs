//! CPU-side mesh data and built-in primitive generators.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// A vertex as uploaded to the GPU.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// Indexed triangle list, counter-clockwise winding.
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    fn push_face(&mut self, n: Vec3, u: Vec3, v: Vec3, hu: f32, hv: f32, center: Vec3) {
        let base = self.vertices.len() as u32;
        let corners = [(-1.0, -1.0, 0.0, 1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0), (-1.0, 1.0, 0.0, 0.0)];
        for (su, sv, tu, tv) in corners {
            let p = center + u * (su * hu) + v * (sv * hv);
            self.vertices.push(Vertex { position: p.to_array(), normal: n.to_array(), uv: [tu, tv] });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Axis-aligned cube centred at the origin with the given edge length.
    pub fn cube(size: f32) -> Self {
        let h = size * 0.5;
        let mut m = Self::default();
        // (normal, u, v) with u x v == normal so winding is CCW seen from outside.
        let faces = [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (Vec3::NEG_Z, Vec3::Y, Vec3::X),
        ];
        for (n, u, v) in faces {
            m.push_face(n, u, v, h, h, n * h);
        }
        m
    }

    /// Flat square on the XZ plane facing +Y, centred at the origin.
    pub fn plane(size: f32) -> Self {
        let mut m = Self::default();
        m.push_face(Vec3::Y, Vec3::Z, Vec3::X, size * 0.5, size * 0.5, Vec3::ZERO);
        m
    }

    /// UV sphere centred at the origin.
    pub fn uv_sphere(radius: f32, sectors: u32, rings: u32) -> Self {
        let (sectors, rings) = (sectors.max(3), rings.max(2));
        let mut m = Self::default();
        for i in 0..=rings {
            let theta = std::f32::consts::PI * i as f32 / rings as f32;
            for j in 0..=sectors {
                let phi = std::f32::consts::TAU * j as f32 / sectors as f32;
                let n = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
                m.vertices.push(Vertex {
                    position: (n * radius).to_array(),
                    normal: n.to_array(),
                    uv: [j as f32 / sectors as f32, i as f32 / rings as f32],
                });
            }
        }
        for i in 0..rings {
            for j in 0..sectors {
                let a = i * (sectors + 1) + j;
                let b = a + sectors + 1;
                m.indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every non-degenerate triangle must face the same way as its vertex normals.
    fn assert_winding_matches_normals(m: &MeshData) {
        for tri in m.indices.chunks(3) {
            let v: Vec<_> = tri.iter().map(|&i| &m.vertices[i as usize]).collect();
            let p: Vec<Vec3> = v.iter().map(|v| Vec3::from(v.position)).collect();
            let face = (p[1] - p[0]).cross(p[2] - p[0]);
            if face.length_squared() < 1e-12 {
                continue; // degenerate triangle at a sphere pole
            }
            let n = Vec3::from(v[0].normal) + Vec3::from(v[1].normal) + Vec3::from(v[2].normal);
            assert!(face.dot(n) > 0.0, "triangle {tri:?} is wound the wrong way");
        }
    }

    #[test]
    fn cube_counts_and_winding() {
        let m = MeshData::cube(2.0);
        assert_eq!((m.vertices.len(), m.indices.len()), (24, 36));
        assert_winding_matches_normals(&m);
    }

    #[test]
    fn plane_faces_up() {
        let m = MeshData::plane(4.0);
        assert_winding_matches_normals(&m);
        assert!(m.vertices.iter().all(|v| v.normal == [0.0, 1.0, 0.0]));
    }

    #[test]
    fn sphere_winding_and_radius() {
        let m = MeshData::uv_sphere(1.5, 16, 8);
        assert_winding_matches_normals(&m);
        for v in &m.vertices {
            assert!((Vec3::from(v.position).length() - 1.5).abs() < 1e-4);
        }
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
    }
}
