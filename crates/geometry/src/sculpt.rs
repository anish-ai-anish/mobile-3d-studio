//! Fixed-topology sculpt operations. Work is O(vertices + edges) per sample and never
//! allocates new topology, which keeps touch strokes predictable on low-memory phones.
use crate::{Mesh, MeshError, Vec3};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Symmetry {
    pub x: bool,
    pub y: bool,
    pub z: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    Clay,
    Smooth,
    Inflate,
    Grab,
    Flatten,
    Pinch,
}

#[derive(Clone, Copy, Debug)]
pub struct StrokeSample {
    pub center: Vec3,
    pub grab_delta: Vec3,
    pub radius: f32,
    /// UI strength normalized to 0..=1.
    pub strength: f32,
    /// Finger pressure normalized to 0..=1; touch devices without pressure should pass 1.
    pub pressure: f32,
    /// Screen-space motion speed normalized to 0..=1, dampening rapid strokes.
    pub velocity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexChange {
    pub index: u32,
    pub before: Vec3,
    pub after: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshDelta {
    pub changes: Vec<VertexChange>,
}

fn mirrors(value: f32, enabled: bool) -> [f32; 2] {
    if enabled {
        [value, -value]
    } else {
        [value, value]
    }
}
fn smooth_falloff(distance: f32, radius: f32) -> f32 {
    let t = (1.0 - distance / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Apply one sampled brush dab. `symmetry` mirrors the stroke about the world origin.
/// The returned delta stores only touched vertices and can be pushed onto `UndoStack`.
pub fn apply_brush(
    mesh: &mut Mesh,
    sample: StrokeSample,
    brush: Brush,
    symmetry: Symmetry,
) -> Result<MeshDelta, MeshError> {
    mesh.validate()?;
    if !sample.center.is_finite()
        || !sample.grab_delta.is_finite()
        || !sample.radius.is_finite()
        || sample.radius <= 0.0
        || !sample.strength.is_finite()
        || !sample.pressure.is_finite()
        || !sample.velocity.is_finite()
    {
        return Err(MeshError::InvalidParameter);
    }
    if mesh.normals.len() != mesh.positions.len() {
        mesh.recalculate_normals();
    }
    let mut centers = Vec::with_capacity(8);
    for x in mirrors(sample.center.x, symmetry.x) {
        for y in mirrors(sample.center.y, symmetry.y) {
            for z in mirrors(sample.center.z, symmetry.z) {
                let c = Vec3::new(x, y, z);
                if !centers.iter().any(|q: &Vec3| (*q - c).length_squared() < 1.0e-12) {
                    centers.push(c);
                }
            }
        }
    }
    let adjacency = if brush == Brush::Smooth { Some(build_adjacency(mesh)?) } else { None };
    let smooth_source = if brush == Brush::Smooth { Some(mesh.positions.clone()) } else { None };
    let mut change_slot = vec![u32::MAX; mesh.positions.len()];
    let mut delta = MeshDelta::default();
    let amount = sample.strength.clamp(0.0, 1.0) * (0.25 + 0.75 * sample.pressure.clamp(0.0, 1.0))
        / (1.0 + sample.velocity.clamp(0.0, 1.0) * 0.75);
    let r2 = sample.radius * sample.radius;

    for center in centers {
        let mirror_sign = Vec3::new(
            if center.x.signum() != sample.center.x.signum() && symmetry.x { -1.0 } else { 1.0 },
            if center.y.signum() != sample.center.y.signum() && symmetry.y { -1.0 } else { 1.0 },
            if center.z.signum() != sample.center.z.signum() && symmetry.z { -1.0 } else { 1.0 },
        );
        for i in 0..mesh.positions.len() {
            let original = mesh.positions[i];
            let distance2 = (original - center).length_squared();
            if distance2 > r2 {
                continue;
            }
            let distance = distance2.sqrt();
            let weight = smooth_falloff(distance, sample.radius) * amount;
            if weight <= 0.0 {
                continue;
            }
            let normal = mesh.normals[i];
            let influence = match brush {
                Brush::Clay => normal * (sample.radius * 0.12 * weight),
                Brush::Inflate => normal * (sample.radius * 0.2 * weight),
                Brush::Grab => {
                    Vec3::new(
                        sample.grab_delta.x * mirror_sign.x,
                        sample.grab_delta.y * mirror_sign.y,
                        sample.grab_delta.z * mirror_sign.z,
                    ) * weight
                }
                Brush::Flatten => normal * (-(original - center).dot(normal) * weight),
                Brush::Pinch => (center - original).normalized() * (sample.radius * 0.12 * weight),
                Brush::Smooth => {
                    let neighbors = &adjacency.as_ref().unwrap()[i];
                    if neighbors.is_empty() {
                        Vec3::ZERO
                    } else {
                        let source = smooth_source.as_ref().unwrap();
                        let sum = neighbors.iter().fold(Vec3::ZERO, |acc, &j| acc + source[j]);
                        (sum / neighbors.len() as f32 - original) * weight
                    }
                }
            };
            if influence.length_squared() <= 1.0e-16 {
                continue;
            }
            if change_slot[i] == u32::MAX {
                change_slot[i] = delta.changes.len() as u32;
                delta.changes.push(VertexChange {
                    index: i as u32,
                    before: original,
                    after: original,
                });
            }
            mesh.positions[i] = original + influence;
            delta.changes[change_slot[i] as usize].after = mesh.positions[i];
        }
    }
    delta.changes.retain(|change| (change.after - change.before).length_squared() > 1.0e-16);
    if !delta.changes.is_empty() {
        mesh.recalculate_normals();
    }
    Ok(delta)
}

fn build_adjacency(mesh: &Mesh) -> Result<Vec<Vec<usize>>, MeshError> {
    let mut adjacency = vec![Vec::new(); mesh.positions.len()];
    for tri in &mesh.triangles {
        let [a, b, c] = tri.0.map(|i| i as usize);
        for (from, to) in [(a, b), (a, c), (b, a), (b, c), (c, a), (c, b)] {
            if !adjacency[from].contains(&to) {
                adjacency[from].push(to);
            }
        }
    }
    Ok(adjacency)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uv_sphere;
    fn sample() -> StrokeSample {
        StrokeSample {
            center: Vec3::new(0.0, 1.0, 0.0),
            grab_delta: Vec3::new(0.0, 0.2, 0.0),
            radius: 0.8,
            strength: 0.8,
            pressure: 1.0,
            velocity: 0.0,
        }
    }

    #[test]
    fn inflate_changes_only_vertices_inside_radius_and_returns_delta() {
        let mut mesh = uv_sphere(16, 8).unwrap();
        let before = mesh.positions.clone();
        let delta = apply_brush(&mut mesh, sample(), Brush::Inflate, Symmetry::default()).unwrap();
        assert!(!delta.changes.is_empty());
        assert!(delta
            .changes
            .iter()
            .all(|c| (mesh.positions[c.index as usize] - before[c.index as usize])
                .length_squared()
                > 0.0));
        assert!(mesh
            .positions
            .iter()
            .zip(before)
            .enumerate()
            .filter(|(i, _)| !delta.changes.iter().any(|c| c.index as usize == *i))
            .all(|(i, (a, b))| *a == b && mesh.positions[i] == b));
    }

    #[test]
    fn symmetry_touches_both_sides_and_invalid_input_is_rejected() {
        let mut mesh = uv_sphere(20, 10).unwrap();
        let s = StrokeSample { center: Vec3::new(0.7, 0.0, 0.0), radius: 0.4, ..sample() };
        let delta =
            apply_brush(&mut mesh, s, Brush::Grab, Symmetry { x: true, y: false, z: false })
                .unwrap();
        assert!(delta.changes.iter().any(|c| mesh.positions[c.index as usize].x > 0.0));
        assert!(delta.changes.iter().any(|c| mesh.positions[c.index as usize].x < 0.0));
        let bad = StrokeSample { radius: f32::NAN, ..sample() };
        assert_eq!(
            apply_brush(&mut mesh, bad, Brush::Clay, Symmetry::default()).unwrap_err(),
            MeshError::InvalidParameter
        );
    }

    #[test]
    fn every_brush_returns_sparse_changes() {
        for brush in
            [Brush::Clay, Brush::Smooth, Brush::Inflate, Brush::Grab, Brush::Flatten, Brush::Pinch]
        {
            let mut mesh = uv_sphere(12, 6).unwrap();
            let delta = apply_brush(&mut mesh, sample(), brush, Symmetry::default()).unwrap();
            assert!(!delta.changes.is_empty(), "{brush:?}");
            assert!(delta.changes.len() <= mesh.positions.len());
        }
    }
}
