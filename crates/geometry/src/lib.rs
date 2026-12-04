//! Small, dependency-free geometry core intended to remain usable on Android ARM64.
//! Mesh data is contiguous and index-based to keep upload and memory costs predictable.

use core::ops::{Add, AddAssign, Div, Mul, Sub};

pub mod history;
pub mod operations;
pub mod primitives;
pub mod sculpt;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }
    pub fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }
    pub fn length_squared(self) -> f32 {
        self.dot(self)
    }
    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1.0e-12 {
            self / len
        } else {
            Self::ZERO
        }
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self::new(self.x + r.x, self.y + r.y, self.z + r.z)
    }
}
impl AddAssign for Vec3 {
    fn add_assign(&mut self, r: Self) {
        *self = *self + r;
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        Self::new(self.x - r.x, self.y - r.y, self.z - r.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, s: f32) -> Self {
        Self::new(self.x / s, self.y / s, self.z / s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triangle(pub [u32; 3]);

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub triangles: Vec<Triangle>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeshError {
    Empty,
    NonFiniteVertex(usize),
    IndexOutOfBounds { triangle: usize, index: u32 },
    TooManyVertices,
    InvalidResolution,
    InvalidParameter,
}

impl Mesh {
    pub fn validate(&self) -> Result<(), MeshError> {
        if self.positions.is_empty() || self.triangles.is_empty() {
            return Err(MeshError::Empty);
        }
        for (i, p) in self.positions.iter().enumerate() {
            if !p.is_finite() {
                return Err(MeshError::NonFiniteVertex(i));
            }
        }
        for (ti, tri) in self.triangles.iter().enumerate() {
            for &index in &tri.0 {
                if index as usize >= self.positions.len() {
                    return Err(MeshError::IndexOutOfBounds { triangle: ti, index });
                }
            }
        }
        Ok(())
    }

    /// Recomputes area-weighted smooth vertex normals. Degenerate faces contribute nothing.
    pub fn recalculate_normals(&mut self) {
        self.normals.clear();
        self.normals.resize(self.positions.len(), Vec3::ZERO);
        for tri in &self.triangles {
            let [a, b, c] = tri.0.map(|i| i as usize);
            let face = (self.positions[b] - self.positions[a])
                .cross(self.positions[c] - self.positions[a]);
            self.normals[a] += face;
            self.normals[b] += face;
            self.normals[c] += face;
        }
        for (normal, position) in self.normals.iter_mut().zip(&self.positions) {
            *normal = if normal.length_squared() > 1.0e-20 {
                normal.normalized()
            } else {
                position.normalized()
            };
        }
    }

    /// Centers the mesh and scales its longest axis to `target_size`.
    pub fn normalize_scale(&mut self, target_size: f32) -> Result<(), MeshError> {
        self.validate()?;
        if !target_size.is_finite() || target_size <= 0.0 {
            return Err(MeshError::InvalidResolution);
        }
        let mut min = self.positions[0];
        let mut max = self.positions[0];
        for p in &self.positions {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            min.z = min.z.min(p.z);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
            max.z = max.z.max(p.z);
        }
        let center = (min + max) * 0.5;
        let extent = max - min;
        let longest = extent.x.max(extent.y).max(extent.z);
        if longest <= 1.0e-12 {
            return Err(MeshError::InvalidResolution);
        }
        let scale = target_size / longest;
        for p in &mut self.positions {
            *p = (*p - center) * scale;
        }
        self.recalculate_normals();
        Ok(())
    }
}

/// Generate a unit UV sphere. `segments >= 3`, `rings >= 2`.
pub fn uv_sphere(segments: u32, rings: u32) -> Result<Mesh, MeshError> {
    if segments < 3 || rings < 2 {
        return Err(MeshError::InvalidResolution);
    }
    let vertex_count = (segments as u64 + 1) * (rings as u64 + 1);
    if vertex_count > u32::MAX as u64 {
        return Err(MeshError::TooManyVertices);
    }
    let mut mesh = Mesh::default();
    for y in 0..=rings {
        let v = y as f32 / rings as f32;
        let theta = v * core::f32::consts::PI;
        let sy = if y == 0 {
            1.0
        } else if y == rings {
            -1.0
        } else {
            theta.cos()
        };
        let ring = if y == 0 || y == rings { 0.0 } else { theta.sin() };
        for x in 0..=segments {
            let u = x as f32 / segments as f32;
            let phi = u * core::f32::consts::TAU;
            mesh.positions.push(Vec3::new(ring * phi.cos(), sy, ring * phi.sin()));
        }
    }
    let row = segments + 1;
    for y in 0..rings {
        for x in 0..segments {
            let a = y * row + x;
            let b = a + row;
            mesh.triangles.push(Triangle([a, a + 1, b]));
            mesh.triangles.push(Triangle([a + 1, b + 1, b]));
        }
    }
    mesh.recalculate_normals();
    Ok(mesh)
}

/// Generate a unit cube with per-face vertices so its normals stay crisp.
pub fn cube() -> Mesh {
    let mut mesh = Mesh::default();
    let faces = [
        (
            Vec3::new(0.0, 0.0, 1.0),
            [(-1.0, -1.0, 1.0), (1.0, -1.0, 1.0), (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0)],
        ),
        (
            Vec3::new(0.0, 0.0, -1.0),
            [(1.0, -1.0, -1.0), (-1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (1.0, 1.0, -1.0)],
        ),
        (
            Vec3::new(1.0, 0.0, 0.0),
            [(1.0, -1.0, 1.0), (1.0, -1.0, -1.0), (1.0, 1.0, -1.0), (1.0, 1.0, 1.0)],
        ),
        (
            Vec3::new(-1.0, 0.0, 0.0),
            [(-1.0, -1.0, -1.0), (-1.0, -1.0, 1.0), (-1.0, 1.0, 1.0), (-1.0, 1.0, -1.0)],
        ),
        (
            Vec3::new(0.0, 1.0, 0.0),
            [(-1.0, 1.0, 1.0), (1.0, 1.0, 1.0), (1.0, 1.0, -1.0), (-1.0, 1.0, -1.0)],
        ),
        (
            Vec3::new(0.0, -1.0, 0.0),
            [(-1.0, -1.0, -1.0), (1.0, -1.0, -1.0), (1.0, -1.0, 1.0), (-1.0, -1.0, 1.0)],
        ),
    ];
    for (normal, corners) in faces {
        let base = mesh.positions.len() as u32;
        for (x, y, z) in corners {
            mesh.positions.push(Vec3::new(x, y, z));
            mesh.normals.push(normal);
        }
        mesh.triangles.push(Triangle([base, base + 1, base + 2]));
        mesh.triangles.push(Triangle([base, base + 2, base + 3]));
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_has_crisp_normals_and_valid_indices() {
        let mesh = cube();
        assert_eq!(mesh.positions.len(), 24);
        assert_eq!(mesh.triangles.len(), 12);
        assert!(mesh.validate().is_ok());
        assert_eq!(mesh.normals[0], Vec3::new(0.0, 0.0, 1.0));
    }

    #[test]
    fn sphere_has_expected_topology_and_unit_positions() {
        let mesh = uv_sphere(16, 8).unwrap();
        assert_eq!(mesh.positions.len(), 17 * 9);
        assert_eq!(mesh.triangles.len(), 16 * 8 * 2);
        assert!(mesh.positions.iter().all(|p| (p.length() - 1.0).abs() < 1.0e-5));
        for (index, (position, normal)) in mesh.positions.iter().zip(&mesh.normals).enumerate() {
            assert!(
                position.dot(*normal) > 0.0,
                "inward/zero normal at {index}: {position:?} {normal:?}"
            );
        }
        assert!(mesh.validate().is_ok());
    }

    #[test]
    fn normalization_centers_and_scales() {
        let mut mesh = cube();
        mesh.normalize_scale(2.0).unwrap();
        assert!(mesh
            .positions
            .iter()
            .all(|p| p.x.abs() <= 1.0 && p.y.abs() <= 1.0 && p.z.abs() <= 1.0));
        assert!((mesh.positions[0].length() - 3.0_f32.sqrt()).abs() < 1.0e-5);
    }

    #[test]
    fn rejects_bad_resolution_and_bad_indices() {
        assert_eq!(uv_sphere(2, 2).unwrap_err(), MeshError::InvalidResolution);
        let mut mesh = cube();
        mesh.triangles[0] = Triangle([0, 1, u32::MAX]);
        assert!(matches!(mesh.validate(), Err(MeshError::IndexOutOfBounds { .. })));
    }
}
