//! Predictable mesh-wide editing operations with explicit workload limits.
use crate::{Mesh, MeshError, Triangle, Vec3};
use std::collections::{HashMap, HashSet};

/// Perform one shared-edge midpoint subdivision. Refuses the operation before allocation
/// if its fourfold triangle expansion would exceed `max_triangles`.
pub fn subdivide_once(mesh: &mut Mesh, max_triangles: usize) -> Result<(), MeshError> {
    mesh.validate()?;
    let needed = mesh.triangles.len().checked_mul(4).ok_or(MeshError::TooManyVertices)?;
    if needed > max_triangles {
        return Err(MeshError::TooManyVertices);
    }
    let mut midpoint = HashMap::<(u32, u32), u32>::with_capacity(mesh.triangles.len());
    let mut positions = mesh.positions.clone();
    let mut triangles = Vec::with_capacity(needed);
    let edge_midpoint = |a: u32,
                         b: u32,
                         positions: &mut Vec<Vec3>,
                         cache: &mut HashMap<(u32, u32), u32>|
     -> Result<u32, MeshError> {
        let key = if a < b { (a, b) } else { (b, a) };
        if let Some(&index) = cache.get(&key) {
            return Ok(index);
        }
        if positions.len() >= u32::MAX as usize {
            return Err(MeshError::TooManyVertices);
        }
        let index = positions.len() as u32;
        positions.push((mesh.positions[a as usize] + mesh.positions[b as usize]) * 0.5);
        cache.insert(key, index);
        Ok(index)
    };
    for Triangle([a, b, c]) in &mesh.triangles {
        let ab = edge_midpoint(*a, *b, &mut positions, &mut midpoint)?;
        let bc = edge_midpoint(*b, *c, &mut positions, &mut midpoint)?;
        let ca = edge_midpoint(*c, *a, &mut positions, &mut midpoint)?;
        triangles.extend_from_slice(&[
            Triangle([*a, ab, ca]),
            Triangle([ab, *b, bc]),
            Triangle([ca, bc, *c]),
            Triangle([ab, bc, ca]),
        ]);
    }
    mesh.positions = positions;
    mesh.triangles = triangles;
    mesh.recalculate_normals();
    Ok(())
}

/// Apply uniform Laplacian smoothing using a snapshot per iteration (Jacobi update).
/// The operation keeps topology fixed and is bounded to 64 passes per call.
pub fn laplacian_smooth(mesh: &mut Mesh, iterations: u32, strength: f32) -> Result<(), MeshError> {
    mesh.validate()?;
    if iterations > 64 || !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
        return Err(MeshError::InvalidParameter);
    }
    if iterations == 0 || strength == 0.0 {
        return Ok(());
    }
    let mut neighbors = vec![Vec::<usize>::new(); mesh.positions.len()];
    for Triangle([a, b, c]) in &mesh.triangles {
        for (u, v) in [(*a, *b), (*a, *c), (*b, *a), (*b, *c), (*c, *a), (*c, *b)] {
            let list = &mut neighbors[u as usize];
            if !list.contains(&(v as usize)) {
                list.push(v as usize);
            }
        }
    }
    for _ in 0..iterations {
        let source = mesh.positions.clone();
        for (i, adjacent) in neighbors.iter().enumerate() {
            if adjacent.is_empty() {
                continue;
            }
            let average =
                adjacent.iter().fold(Vec3::ZERO, |sum, &j| sum + source[j]) / adjacent.len() as f32;
            mesh.positions[i] = source[i] + (average - source[i]) * strength;
        }
    }
    mesh.recalculate_normals();
    Ok(())
}

/// Reduce triangle count by clustering nearby vertices into a spatial grid and removing
/// degenerate/duplicate faces. This is an ingestion safety valve rather than QEM.
pub fn decimate_to_triangles(mesh: &mut Mesh, target_triangles: usize) -> Result<(), MeshError> {
    mesh.validate()?;
    if target_triangles < 4 {
        return Err(MeshError::InvalidParameter);
    }
    if mesh.triangles.len() <= target_triangles {
        return Ok(());
    }
    let mut min = mesh.positions[0];
    let mut max = mesh.positions[0];
    for p in &mesh.positions {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        min.z = min.z.min(p.z);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
        max.z = max.z.max(p.z);
    }
    let extent = max - min;
    let mut resolution = ((target_triangles as f64 / 2.0).sqrt().ceil() as u32).clamp(2, 2048);
    loop {
        let mut bins = HashMap::<(u32, u32, u32), (Vec3, u32)>::new();
        let mut remap = Vec::with_capacity(mesh.positions.len());
        for p in &mesh.positions {
            let cell = |v: f32, lo: f32, span: f32| {
                if span <= 1.0e-12 {
                    0
                } else {
                    (((v - lo) / span * resolution as f32).floor() as u32).min(resolution - 1)
                }
            };
            let key = (
                cell(p.x, min.x, extent.x),
                cell(p.y, min.y, extent.y),
                cell(p.z, min.z, extent.z),
            );
            let entry = bins.entry(key).or_insert((Vec3::ZERO, 0));
            entry.0 += *p;
            entry.1 += 1;
            remap.push(key);
        }
        let mut keys = HashMap::<(u32, u32, u32), u32>::with_capacity(bins.len());
        let mut positions = Vec::with_capacity(bins.len());
        for (key, (sum, count)) in bins {
            keys.insert(key, positions.len() as u32);
            positions.push(sum / count as f32);
        }
        let mut triangles = Vec::with_capacity(mesh.triangles.len().min(target_triangles));
        let mut seen =
            HashSet::<[u32; 3]>::with_capacity(target_triangles.min(mesh.triangles.len()));
        for Triangle([a, b, c]) in &mesh.triangles {
            let t =
                [keys[&remap[*a as usize]], keys[&remap[*b as usize]], keys[&remap[*c as usize]]];
            if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
                continue;
            }
            let mut sorted = t;
            sorted.sort_unstable();
            if !seen.insert(sorted) {
                continue;
            }
            triangles.push(Triangle(t));
        }
        if triangles.len() <= target_triangles {
            if triangles.is_empty() {
                return Err(MeshError::InvalidParameter);
            }
            mesh.positions = positions;
            mesh.triangles = triangles;
            mesh.recalculate_normals();
            return Ok(());
        }
        if resolution <= 2 {
            return Err(MeshError::InvalidParameter);
        }
        resolution = (resolution * 3 / 4).max(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cube, uv_sphere};

    #[test]
    fn subdivision_preserves_topology_and_obeys_limit() {
        let mut mesh = cube();
        let original = mesh.triangles.len();
        assert_eq!(subdivide_once(&mut mesh, original * 4 - 1), Err(MeshError::TooManyVertices));
        assert_eq!(mesh.triangles.len(), original);
        subdivide_once(&mut mesh, original * 4).unwrap();
        assert_eq!(mesh.triangles.len(), original * 4);
        assert!(mesh.validate().is_ok());
    }

    #[test]
    fn laplacian_is_bounded_and_preserves_topology() {
        let mut mesh = uv_sphere(12, 6).unwrap();
        let count = mesh.triangles.len();
        laplacian_smooth(&mut mesh, 2, 0.15).unwrap();
        assert_eq!(mesh.triangles.len(), count);
        assert!(mesh.validate().is_ok());
        assert_eq!(laplacian_smooth(&mut mesh, 65, 0.2), Err(MeshError::InvalidParameter));
    }

    #[test]
    fn clustering_decimator_respects_face_budget() {
        let mut mesh = uv_sphere(64, 32).unwrap();
        decimate_to_triangles(&mut mesh, 500).unwrap();
        assert!(mesh.triangles.len() <= 500);
        assert!(mesh.validate().is_ok());
    }
}
