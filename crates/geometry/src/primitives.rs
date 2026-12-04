//! Additional procedural primitives. Resolutions are capped to avoid accidental large allocations.
use crate::{Mesh, MeshError, Triangle, Vec3};
const MAX_SEGMENTS: u32 = 256;

/// Unit-radius cylinder centered at origin, spanning y=-1..1, with capped ends.
pub fn cylinder(segments: u32) -> Result<Mesh, MeshError> {
    if !(3..=MAX_SEGMENTS).contains(&segments) {
        return Err(MeshError::InvalidResolution);
    }
    let mut mesh = Mesh::default();
    // Side uses separate rings and smooth radial normals.
    for y in [-1.0_f32, 1.0] {
        for i in 0..segments {
            let a = core::f32::consts::TAU * i as f32 / segments as f32;
            mesh.positions.push(Vec3::new(a.cos(), y, a.sin()));
            mesh.normals.push(Vec3::new(a.cos(), 0.0, a.sin()));
        }
    }
    for i in 0..segments {
        let n = (i + 1) % segments;
        mesh.triangles.push(Triangle([i, segments + i, n]));
        mesh.triangles.push(Triangle([n, segments + i, segments + n]));
    }
    // Flat cap center/rim vertices ensure crisp normals.
    for (y, normal, top) in
        [(-1.0, Vec3::new(0.0, -1.0, 0.0), false), (1.0, Vec3::new(0.0, 1.0, 0.0), true)]
    {
        let center = mesh.positions.len() as u32;
        mesh.positions.push(Vec3::new(0.0, y, 0.0));
        mesh.normals.push(normal);
        let ring = mesh.positions.len() as u32;
        for i in 0..segments {
            let a = core::f32::consts::TAU * i as f32 / segments as f32;
            mesh.positions.push(Vec3::new(a.cos(), y, a.sin()));
            mesh.normals.push(normal);
        }
        for i in 0..segments {
            let n = (i + 1) % segments;
            if top {
                mesh.triangles.push(Triangle([center, ring + n, ring + i]));
            } else {
                mesh.triangles.push(Triangle([center, ring + i, ring + n]));
            }
        }
    }
    Ok(mesh)
}

/// Y-axis torus with major radius 1 and minor radius `tube_radius`.
pub fn torus(major_segments: u32, tube_segments: u32, tube_radius: f32) -> Result<Mesh, MeshError> {
    if !(3..=MAX_SEGMENTS).contains(&major_segments)
        || !(3..=MAX_SEGMENTS).contains(&tube_segments)
        || !tube_radius.is_finite()
        || tube_radius <= 0.0
        || tube_radius >= 1.0
    {
        return Err(MeshError::InvalidResolution);
    }
    let count = (major_segments as u64 + 1) * (tube_segments as u64 + 1);
    if count > u32::MAX as u64 {
        return Err(MeshError::TooManyVertices);
    }
    let mut mesh = Mesh::default();
    for i in 0..=major_segments {
        let u = core::f32::consts::TAU * i as f32 / major_segments as f32;
        let (su, cu) = u.sin_cos();
        for j in 0..=tube_segments {
            let v = core::f32::consts::TAU * j as f32 / tube_segments as f32;
            let (sv, cv) = v.sin_cos();
            let radial = 1.0 + tube_radius * cv;
            mesh.positions.push(Vec3::new(radial * cu, tube_radius * sv, radial * su));
            mesh.normals.push(Vec3::new(cv * cu, sv, cv * su).normalized());
        }
    }
    let row = tube_segments + 1;
    for i in 0..major_segments {
        for j in 0..tube_segments {
            let a = i * row + j;
            let b = a + row;
            mesh.triangles.push(Triangle([a, a + 1, b]));
            mesh.triangles.push(Triangle([a + 1, b + 1, b]));
        }
    }
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cylinder_and_torus_have_valid_meshes() {
        let c = cylinder(24).unwrap();
        assert_eq!(c.triangles.len(), 24 * 4);
        assert!(c.validate().is_ok());
        let [a, b, d] = c.triangles[0].0.map(|i| c.positions[i as usize]);
        let face = (b - a).cross(d - a);
        assert!(face.dot((a + b + d) / 3.0) > 0.0);
        let t = torus(24, 12, 0.25).unwrap();
        assert_eq!(t.triangles.len(), 24 * 12 * 2);
        assert!(t.validate().is_ok());
    }
    #[test]
    fn rejects_unbounded_or_invalid_resolution() {
        assert_eq!(cylinder(1000).unwrap_err(), MeshError::InvalidResolution);
        assert_eq!(torus(12, 12, 1.0).unwrap_err(), MeshError::InvalidResolution);
    }
}
