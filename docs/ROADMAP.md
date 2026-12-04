# Roadmap and current implementation status

## Implemented and verified in the Rust workspace

- Indexed geometry core with finite/index validation, area-weighted normals, normalization and unit primitives.
- UV sphere, crisp-face cube, capped cylinder and torus generation.
- Clay, Smooth, Inflate, Grab, Flatten and Pinch fixed-topology brush kernels; X/Y/Z symmetry; velocity/pressure attenuation.
- Sparse bounded undo/redo, midpoint subdivision, Laplacian smoothing and spatial clustering decimation.
- OBJ, ASCII/binary STL and minimal indexed single-primitive GLB import/export; validated conversion and normalized/budgeted ingestion.
- Provider-neutral asynchronous REST connection check, latency result, job submission/polling, cancellation and bounded model download. No provider's private schema is assumed.
- `egui` editor-shell library with surface-near sculpt picking, background orbit, pinch zoom/pan, quick two-finger undo and three-finger redo routing; Rust C ABI crate. Gesture behavior is not yet Android-integrated or device-verified.
- GLES3 native renderer proof consumes a Rust-generated indexed sphere; Android Gradle and CI arm64 build configuration.

Rust verification run in the project environment: `cargo fmt --all`, strict `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` succeeded. The test suite contains 22 passing tests.

## Required before claiming a complete Android app

1. Integrate the Rust `egui` context, input events, output meshes/textures and app state with the Android Activity and native renderer.
2. Integrate the shell touch state machine with Android input and viewport coordinates; add cancellation and pressure-fallback tests and validate on device. Shell-level routing exists but is not Android-integrated or device-tested.
3. Implement and verify Vulkan 1.1 initialization/surface/swapchain/resource recovery, with GLES 3 fallback. Current C++ renderer is GLES-only and displays the Rust sphere proof.
4. Add native renderer mesh upload/update APIs, camera matrices, materials and requested MatCap/PBR/wireframe/X-ray modes.
5. Add AI drawer, secure runtime credential entry, provider-specific documented Tripo/Meshy/custom adapters, API/credit checks, progress/cancel, and generation-to-viewport handoff.
6. Add Android Storage Access Framework file picking/saving and connect OBJ/STL/GLB formats to UI.
7. Add on-device Redmi 9 Prime profiling, memory/triangle budgets, orientation/lifecycle tests, and APK install smoke test.
8. Build/release artifact verification in CI; this sandbox has no Android SDK/NDK and therefore has not produced an APK.
