use serde_json::{json, Value};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triangle(pub [u32; 3]);
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub triangles: Vec<Triangle>,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub vertices: usize,
    pub triangles: usize,
    pub input_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self { vertices: 2_000_000, triangles: 4_000_000, input_bytes: 512 * 1024 * 1024 }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Invalid(&'static str),
    Limit(&'static str),
    Utf8,
    Json(String),
    Overflow,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}
impl Mesh {
    pub fn validate(&self, limits: Limits) -> Result<(), Error> {
        if self.positions.is_empty() || self.triangles.is_empty() {
            return Err(Error::Invalid("mesh must contain vertices and triangles"));
        }
        if self.positions.len() > limits.vertices {
            return Err(Error::Limit("vertices"));
        }
        if self.triangles.len() > limits.triangles {
            return Err(Error::Limit("triangles"));
        }
        if self.positions.iter().any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite()) {
            return Err(Error::Invalid("non-finite position"));
        }
        if !self.normals.is_empty() && self.normals.len() != self.positions.len() {
            return Err(Error::Invalid("normals must be empty or per-vertex"));
        }
        for t in &self.triangles {
            if t.0.iter().any(|&i| i as usize >= self.positions.len()) {
                return Err(Error::Invalid("index out of range"));
            }
        }
        Ok(())
    }
}
fn parse_float(s: &str) -> Result<f32, Error> {
    let v = s.parse::<f32>().map_err(|_| Error::Invalid("invalid float"))?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Error::Invalid("non-finite float"))
    }
}

/// Parses Wavefront OBJ vertices and polygon faces. Supports `v`, `vn`, `f`;
/// faces are fan-triangulated, negative vertex indices are relative to current vertices.
pub fn parse_obj(input: &str, limits: Limits) -> Result<Mesh, Error> {
    if input.len() > limits.input_bytes {
        return Err(Error::Limit("input bytes"));
    }
    let mut m = Mesh::default();
    let mut normals = Vec::new();
    let mut normal_refs = Vec::<Option<usize>>::new();
    for line in input.lines() {
        let mut it = line.split('#').next().unwrap_or("").split_whitespace();
        let Some(kind) = it.next() else { continue };
        match kind {
            "v" => {
                let a: Vec<_> = it.collect();
                if a.len() < 3 {
                    return Err(Error::Invalid("OBJ vertex needs 3 coordinates"));
                }
                m.positions.push(Vec3 {
                    x: parse_float(a[0])?,
                    y: parse_float(a[1])?,
                    z: parse_float(a[2])?,
                });
                if m.positions.len() > limits.vertices {
                    return Err(Error::Limit("vertices"));
                }
            }
            "vn" => {
                let a: Vec<_> = it.collect();
                if a.len() < 3 {
                    return Err(Error::Invalid("OBJ normal needs 3 coordinates"));
                }
                normals.push(Vec3 {
                    x: parse_float(a[0])?,
                    y: parse_float(a[1])?,
                    z: parse_float(a[2])?,
                });
            }
            "f" => {
                let refs: Vec<_> = it.collect();
                if refs.len() < 3 {
                    return Err(Error::Invalid("OBJ face needs 3 vertices"));
                }
                let mut face = Vec::new();
                for r in refs {
                    let mut fields = r.split('/');
                    let raw = fields
                        .next()
                        .unwrap_or("")
                        .parse::<i64>()
                        .map_err(|_| Error::Invalid("invalid OBJ index"))?;
                    if raw == 0 {
                        return Err(Error::Invalid("OBJ indices are one-based"));
                    }
                    let idx = if raw > 0 { raw - 1 } else { m.positions.len() as i64 + raw };
                    if idx < 0 || idx as usize >= m.positions.len() {
                        return Err(Error::Invalid("OBJ index out of range"));
                    }
                    face.push(idx as u32);
                    let _tex = fields.next();
                    let nr = fields
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            s.parse::<usize>().map_err(|_| Error::Invalid("invalid normal index"))
                        })
                        .transpose()?;
                    normal_refs.push(nr.map(|n| n.saturating_sub(1)));
                }
                for i in 1..face.len() - 1 {
                    m.triangles.push(Triangle([face[0], face[i], face[i + 1]]));
                    if m.triangles.len() > limits.triangles {
                        return Err(Error::Limit("triangles"));
                    }
                }
            }
            _ => {}
        }
    }
    if !normals.is_empty()
        && normal_refs.len() == m.triangles.len() * 3
        && normal_refs.iter().all(Option::is_some)
    {
        let ns: Result<Vec<_>, _> = normal_refs
            .iter()
            .map(|r| {
                normals.get(r.unwrap()).copied().ok_or(Error::Invalid("normal index out of range"))
            })
            .collect();
        m.normals = ns?;
    }
    m.validate(limits)?;
    Ok(m)
}
pub fn write_obj(mesh: &Mesh, limits: Limits) -> Result<String, Error> {
    mesh.validate(limits)?;
    let mut s = String::new();
    for p in &mesh.positions {
        s.push_str(&format!("v {} {} {}\n", p.x, p.y, p.z));
    }
    for t in &mesh.triangles {
        s.push_str(&format!("f {} {} {}\n", t.0[0] + 1, t.0[1] + 1, t.0[2] + 1));
    }
    Ok(s)
}

/// Detects binary STL from its exact `84 + facet_count*50` size; otherwise parses ASCII STL.
pub fn parse_stl(data: &[u8], limits: Limits) -> Result<Mesh, Error> {
    if data.len() > limits.input_bytes {
        return Err(Error::Limit("input bytes"));
    }
    if data.len() >= 84 {
        let n = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        let expected = n.checked_mul(50).and_then(|v| v.checked_add(84)).ok_or(Error::Overflow)?;
        if expected == data.len() {
            if n > limits.triangles {
                return Err(Error::Limit("triangles"));
            }
            let mut m = Mesh::default();
            m.positions.try_reserve(n.saturating_mul(3)).map_err(|_| Error::Limit("allocation"))?;
            m.triangles.try_reserve(n).map_err(|_| Error::Limit("allocation"))?;
            let mut off = 84;
            for _ in 0..n {
                let _normal = read_stl_vec(data, &mut off)?;
                let base = m.positions.len() as u32;
                for _ in 0..3 {
                    m.positions.push(read_stl_vec(data, &mut off)?);
                }
                m.triangles.push(Triangle([base, base + 1, base + 2]));
                off += 2;
            }
            if m.positions.is_empty() {
                return Err(Error::Invalid("empty STL"));
            }
            return Ok(m);
        }
    }
    let text = std::str::from_utf8(data).map_err(|_| Error::Utf8)?;
    let mut m = Mesh::default();
    let mut tri = Vec::new();
    for line in text.lines() {
        let w: Vec<_> = line.split_whitespace().collect();
        if w.first() == Some(&"vertex") {
            if w.len() < 4 {
                return Err(Error::Invalid("ASCII STL vertex"));
            }
            tri.push(Vec3 { x: parse_float(w[1])?, y: parse_float(w[2])?, z: parse_float(w[3])? });
            if tri.len() == 3 {
                let b = m.positions.len() as u32;
                m.positions.append(&mut tri);
                m.triangles.push(Triangle([b, b + 1, b + 2]));
                if m.triangles.len() > limits.triangles {
                    return Err(Error::Limit("triangles"));
                }
            }
        }
    }
    if !tri.is_empty() {
        return Err(Error::Invalid("incomplete ASCII STL facet"));
    }
    m.validate(limits)?;
    Ok(m)
}
fn read_stl_vec(d: &[u8], o: &mut usize) -> Result<Vec3, Error> {
    let mut f = [0f32; 3];
    for x in &mut f {
        let b = d.get(*o..*o + 4).ok_or(Error::Invalid("truncated STL"))?;
        *x = f32::from_le_bytes(b.try_into().unwrap());
        *o += 4;
    }
    if f.iter().any(|v| !v.is_finite()) {
        return Err(Error::Invalid("non-finite STL coordinate"));
    }
    Ok(Vec3 { x: f[0], y: f[1], z: f[2] })
}
pub fn write_stl_binary(mesh: &Mesh, limits: Limits) -> Result<Vec<u8>, Error> {
    mesh.validate(limits)?;
    let n = u32::try_from(mesh.triangles.len()).map_err(|_| Error::Overflow)?;
    let mut out = vec![0u8; 84];
    out[..16].copy_from_slice(b"studio-asset STL");
    out[80..84].copy_from_slice(&n.to_le_bytes());
    out.try_reserve(mesh.triangles.len().checked_mul(50).ok_or(Error::Overflow)?)
        .map_err(|_| Error::Limit("allocation"))?;
    for t in &mesh.triangles {
        let [a, b, c] = t.0.map(|i| mesh.positions[i as usize]);
        let u = Vec3 { x: b.x - a.x, y: b.y - a.y, z: b.z - a.z };
        let v = Vec3 { x: c.x - a.x, y: c.y - a.y, z: c.z - a.z };
        let normal =
            Vec3 { x: u.y * v.z - u.z * v.y, y: u.z * v.x - u.x * v.z, z: u.x * v.y - u.y * v.x };
        for p in [normal, a, b, c] {
            for f in [p.x, p.y, p.z] {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    Ok(out)
}
pub fn write_stl_ascii(mesh: &Mesh, limits: Limits) -> Result<String, Error> {
    mesh.validate(limits)?;
    let mut s = String::from("solid mesh\n");
    for t in &mesh.triangles {
        let [a, b, c] = t.0.map(|i| mesh.positions[i as usize]);
        let ux = b.x - a.x;
        let uy = b.y - a.y;
        let uz = b.z - a.z;
        let vx = c.x - a.x;
        let vy = c.y - a.y;
        let vz = c.z - a.z;
        let q = Vec3 { x: uy * vz - uz * vy, y: uz * vx - ux * vz, z: ux * vy - uy * vx };
        let l = (q.x * q.x + q.y * q.y + q.z * q.z).sqrt().max(1e-30);
        s.push_str(&format!(" facet normal {} {} {}\n  outer loop\n", q.x / l, q.y / l, q.z / l));
        for p in [a, b, c] {
            s.push_str(&format!("   vertex {} {} {}\n", p.x, p.y, p.z));
        }
        s.push_str("  endloop\n endfacet\n");
    }
    s.push_str("endsolid mesh\n");
    Ok(s)
}

/// Minimal GLB 2.0 triangle mesh. Import supports one primitive, POSITION and
/// optional indices; export writes POSITION and uint32 indices in a single BIN chunk.
pub fn parse_glb(data: &[u8], limits: Limits) -> Result<Mesh, Error> {
    if data.len() > limits.input_bytes {
        return Err(Error::Limit("input bytes"));
    }
    if data.len() < 20
        || &data[..4] != b"glTF"
        || u32::from_le_bytes(data[4..8].try_into().unwrap()) != 2
        || u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize != data.len()
    {
        return Err(Error::Invalid("GLB header"));
    }
    let mut pos = 12;
    let mut doc = None;
    let mut bin = None;
    while pos + 8 <= data.len() {
        let n = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &data[pos + 4..pos + 8];
        pos += 8;
        if pos.checked_add(n).filter(|&e| e <= data.len()).is_none() {
            return Err(Error::Invalid("GLB chunk bounds"));
        }
        if kind == b"JSON" {
            doc = Some(
                serde_json::from_slice::<Value>(&data[pos..pos + n])
                    .map_err(|e| Error::Json(e.to_string()))?,
            );
        } else if kind == b"BIN\0" {
            bin = Some(&data[pos..pos + n]);
        }
        pos += n;
    }
    let d = doc.ok_or(Error::Invalid("GLB JSON missing"))?;
    let b = bin.ok_or(Error::Invalid("GLB BIN missing"))?;
    let prim = d["meshes"][0]["primitives"][0].clone();
    if prim["mode"].as_u64().unwrap_or(4) != 4 {
        return Err(Error::Invalid("only triangle primitives"));
    }
    let vi =
        prim["attributes"]["POSITION"].as_u64().ok_or(Error::Invalid("POSITION missing"))? as usize;
    let accessor = &d["accessors"][vi];
    if accessor["componentType"].as_u64() != Some(5126) || accessor["type"].as_str() != Some("VEC3")
    {
        return Err(Error::Invalid("POSITION must be float VEC3"));
    }
    let count = accessor["count"].as_u64().ok_or(Error::Invalid("position count"))? as usize;
    if count > limits.vertices {
        return Err(Error::Limit("vertices"));
    }
    let view_i =
        accessor["bufferView"].as_u64().ok_or(Error::Invalid("position bufferView"))? as usize;
    let view = &d["bufferViews"][view_i];
    let off = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + accessor["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = view["byteStride"].as_u64().unwrap_or(12) as usize;
    if stride < 12 {
        return Err(Error::Invalid("invalid position stride"));
    }
    let mut m = Mesh::default();
    for i in 0..count {
        let o = off
            .checked_add(i.checked_mul(stride).ok_or(Error::Overflow)?)
            .ok_or(Error::Overflow)?;
        let x = read_f32(b, o)?;
        let y = read_f32(b, o + 4)?;
        let z = read_f32(b, o + 8)?;
        m.positions.push(Vec3 { x, y, z });
    }
    if let Some(ii) = prim["indices"].as_u64() {
        let a = &d["accessors"][ii as usize];
        let iv = &d["bufferViews"]
            [a["bufferView"].as_u64().ok_or(Error::Invalid("index bufferView"))? as usize];
        let io = iv["byteOffset"].as_u64().unwrap_or(0) as usize
            + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let n = a["count"].as_u64().ok_or(Error::Invalid("index count"))? as usize;
        #[allow(clippy::manual_is_multiple_of)]
        let invalid_index_count = n % 3 != 0 || n / 3 > limits.triangles;
        if invalid_index_count {
            return Err(Error::Invalid("index count"));
        }
        let ct = a["componentType"].as_u64().ok_or(Error::Invalid("index component"))?;
        let size = match ct {
            5123 => 2,
            5125 => 4,
            _ => return Err(Error::Invalid("indices must be uint16/uint32")),
        };
        let mut ix = Vec::with_capacity(n);
        for i in 0..n {
            let o = io + i * size;
            if o + size > b.len() {
                return Err(Error::Invalid("index buffer bounds"));
            }
            ix.push(if size == 2 {
                u16::from_le_bytes(b[o..o + 2].try_into().unwrap()) as u32
            } else {
                u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
            });
        }
        for c in ix.as_chunks::<3>().0 {
            m.triangles.push(Triangle([c[0], c[1], c[2]]));
        }
    } else {
        return Err(Error::Invalid("indexed primitive required"));
    }
    m.validate(limits)?;
    Ok(m)
}
fn read_f32(d: &[u8], o: usize) -> Result<f32, Error> {
    let b = d.get(o..o + 4).ok_or(Error::Invalid("accessor bounds"))?;
    let v = f32::from_le_bytes(b.try_into().unwrap());
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Error::Invalid("non-finite accessor"))
    }
}
fn pad4(v: &mut Vec<u8>, b: u8) {
    while v.len() & 3 != 0 {
        v.push(b)
    }
}
pub fn write_glb(mesh: &Mesh, limits: Limits) -> Result<Vec<u8>, Error> {
    mesh.validate(limits)?;
    let mut bin = Vec::new();
    for p in &mesh.positions {
        for x in [p.x, p.y, p.z] {
            bin.extend_from_slice(&x.to_le_bytes());
        }
    }
    let index_offset = bin.len();
    for t in &mesh.triangles {
        for i in t.0 {
            bin.extend_from_slice(&i.to_le_bytes());
        }
    }
    pad4(&mut bin, 0);
    let (min, max) = mesh.positions.iter().fold(
        ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
        |(mut a, mut b), p| {
            for (i, x) in [p.x, p.y, p.z].into_iter().enumerate() {
                a[i] = a[i].min(x);
                b[i] = b[i].max(x);
            }
            (a, b)
        },
    );
    let doc = json!({"asset":{"version":"2.0","generator":"studio-asset-io"},"buffers":[{"byteLength":bin.len()}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":index_offset,"target":34962},{"buffer":0,"byteOffset":index_offset,"byteLength":mesh.triangles.len()*12,"target":34963}],"accessors":[{"bufferView":0,"componentType":5126,"count":mesh.positions.len(),"type":"VEC3","min":min,"max":max},{"bufferView":1,"componentType":5125,"count":mesh.triangles.len()*3,"type":"SCALAR"}],"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"mode":4}]}],"nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0});
    let mut j = serde_json::to_vec(&doc).map_err(|e| Error::Json(e.to_string()))?;
    pad4(&mut j, b' ');
    let total = 12usize
        .checked_add(8 + j.len())
        .and_then(|v| v.checked_add(8 + bin.len()))
        .ok_or(Error::Overflow)?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(j.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&j);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Mesh {
        Mesh {
            positions: vec![
                Vec3 { x: 0., y: 0., z: 0. },
                Vec3 { x: 1., y: 0., z: 0. },
                Vec3 { x: 0., y: 1., z: 0. },
            ],
            triangles: vec![Triangle([0, 1, 2])],
            normals: vec![],
        }
    }
    #[test]
    fn obj_roundtrip_and_fan() {
        let s = write_obj(&sample(), Limits::default()).unwrap();
        assert_eq!(parse_obj(&s, Limits::default()).unwrap().triangles.len(), 1);
        assert_eq!(
            parse_obj("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf -4 -3 -2 -1", Limits::default())
                .unwrap()
                .triangles
                .len(),
            2
        );
    }
    #[test]
    fn stl_binary_ascii_roundtrip() {
        let m = sample();
        for data in [
            write_stl_binary(&m, Limits::default()).unwrap(),
            write_stl_ascii(&m, Limits::default()).unwrap().into_bytes(),
        ] {
            assert_eq!(parse_stl(&data, Limits::default()).unwrap().triangles.len(), 1);
        }
    }
    #[test]
    fn glb_roundtrip() {
        let b = write_glb(&sample(), Limits::default()).unwrap();
        assert_eq!(parse_glb(&b, Limits::default()).unwrap(), sample());
    }
}
