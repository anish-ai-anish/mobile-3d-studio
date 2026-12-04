//! Bounded mesh interchange and provider-configurable asynchronous AI REST utilities.
//! Format parsing stays isolated while explicit conversions join it to the sculpt core.
pub mod ai_rest;
pub mod mesh_io;

/// Convert parsed interchange data into the editor geometry representation.
pub fn into_geometry_mesh(
    source: mesh_io::Mesh,
    limits: mesh_io::Limits,
) -> Result<studio_geometry::Mesh, mesh_io::Error> {
    source.validate(limits)?;
    let mut result = studio_geometry::Mesh {
        positions: source
            .positions
            .into_iter()
            .map(|p| studio_geometry::Vec3::new(p.x, p.y, p.z))
            .collect(),
        normals: source
            .normals
            .into_iter()
            .map(|n| studio_geometry::Vec3::new(n.x, n.y, n.z))
            .collect(),
        triangles: source.triangles.into_iter().map(|t| studio_geometry::Triangle(t.0)).collect(),
    };
    if result.normals.len() != result.positions.len() {
        result.recalculate_normals();
    }
    result.validate().map_err(|_| mesh_io::Error::Invalid("geometry conversion failed"))?;
    Ok(result)
}

/// Convert editor mesh data for OBJ/STL/GLB exporters.
pub fn from_geometry_mesh(
    source: &studio_geometry::Mesh,
    limits: mesh_io::Limits,
) -> Result<mesh_io::Mesh, mesh_io::Error> {
    let result = mesh_io::Mesh {
        positions: source
            .positions
            .iter()
            .map(|p| mesh_io::Vec3 { x: p.x, y: p.y, z: p.z })
            .collect(),
        normals: source.normals.iter().map(|n| mesh_io::Vec3 { x: n.x, y: n.y, z: n.z }).collect(),
        triangles: source.triangles.iter().map(|t| mesh_io::Triangle(t.0)).collect(),
    };
    result.validate(limits)?;
    Ok(result)
}

/// Normalize an imported/generated mesh to a two-unit bounding box and enforce a GPU face budget.
pub fn normalize_and_decimate(
    source: mesh_io::Mesh,
    limits: mesh_io::Limits,
    max_triangles: usize,
) -> Result<studio_geometry::Mesh, mesh_io::Error> {
    let mut mesh = into_geometry_mesh(source, limits)?;
    mesh.normalize_scale(2.0).map_err(|_| mesh_io::Error::Invalid("cannot normalize mesh"))?;
    studio_geometry::operations::decimate_to_triangles(&mut mesh, max_triangles)
        .map_err(|_| mesh_io::Error::Invalid("cannot meet mesh triangle budget"))?;
    Ok(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ingestion_normalizes_and_applies_budget() {
        let parsed = mesh_io::parse_obj(
            "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nf 1 2 3\nf 1 3 4",
            mesh_io::Limits::default(),
        )
        .unwrap();
        let ready = normalize_and_decimate(parsed, mesh_io::Limits::default(), 16).unwrap();
        assert_eq!(ready.triangles.len(), 2);
        assert!(ready.positions.iter().all(|p| p.x.abs() <= 1.0 && p.y.abs() <= 1.0));
    }
}
