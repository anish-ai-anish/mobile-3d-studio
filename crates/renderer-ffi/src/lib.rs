//! Minimal stable C ABI for transferring geometry buffers to the C++ renderer.
//! Pointers are opaque; callers must use the matching destroy function.
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    ptr, slice,
};
use studio_geometry::{uv_sphere, Mesh};

#[no_mangle]
pub extern "C" fn studio_mesh_new_sphere(segments: u32, rings: u32) -> *mut Mesh {
    catch_unwind(|| {
        uv_sphere(segments, rings)
            .ok()
            .map(|m| Box::into_raw(Box::new(m)))
            .unwrap_or(ptr::null_mut())
    })
    .unwrap_or(ptr::null_mut())
}
#[no_mangle]
/// # Safety
/// `mesh` must be null or a live handle returned by `studio_mesh_new_sphere`, destroyed once.
pub unsafe extern "C" fn studio_mesh_destroy(mesh: *mut Mesh) {
    if !mesh.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(mesh))));
    }
}
#[no_mangle]
/// # Safety
/// `mesh` must be null or a live handle returned by `studio_mesh_new_sphere`.
pub unsafe extern "C" fn studio_mesh_vertex_count(mesh: *const Mesh) -> usize {
    if mesh.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| (*mesh).positions.len())).unwrap_or(0)
}
#[no_mangle]
/// # Safety
/// `mesh` must be null or a live handle returned by `studio_mesh_new_sphere`.
pub unsafe extern "C" fn studio_mesh_index_count(mesh: *const Mesh) -> usize {
    if mesh.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| (*mesh).triangles.len().saturating_mul(3))).unwrap_or(0)
}
/// Copies packed xyz positions. Returns number of floats copied; zero means invalid/capacity too small.
/// # Safety
/// `mesh` must be a live handle; `out` must be writable for `capacity` floats and not alias the mesh.
#[no_mangle]
pub unsafe extern "C" fn studio_mesh_copy_positions(
    mesh: *const Mesh,
    out: *mut f32,
    capacity: usize,
) -> usize {
    if mesh.is_null() || out.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let src = &(*mesh).positions;
        let needed = src.len().saturating_mul(3);
        if capacity < needed {
            return 0;
        }
        let dst = slice::from_raw_parts_mut(out, needed);
        for (i, p) in src.iter().enumerate() {
            dst[i * 3] = p.x;
            dst[i * 3 + 1] = p.y;
            dst[i * 3 + 2] = p.z;
        }
        needed
    }))
    .unwrap_or(0)
}
/// Copies triangle indices as uint32. Returns number of indices copied.
/// # Safety
/// `mesh` must be a live handle; `out` must be writable for `capacity` indices and not alias the mesh.
#[no_mangle]
pub unsafe extern "C" fn studio_mesh_copy_indices(
    mesh: *const Mesh,
    out: *mut u32,
    capacity: usize,
) -> usize {
    if mesh.is_null() || out.is_null() {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let src = &(*mesh).triangles;
        let needed = src.len().saturating_mul(3);
        if capacity < needed {
            return 0;
        }
        let dst = slice::from_raw_parts_mut(out, needed);
        for (i, t) in src.iter().enumerate() {
            dst[i * 3..i * 3 + 3].copy_from_slice(&t.0);
        }
        needed
    }))
    .unwrap_or(0)
}
