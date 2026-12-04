# Mobile 3D Studio

A staged Rust/C++ Android 3D modeling project targeting ARM64 devices such as the Redmi 9 Prime. The repository now contains a tested geometry/editing core, an `egui` studio-shell crate, asset interchange and provider-neutral REST modules, a Rust-to-C++ geometry ABI, and an Android GLES host/build pipeline. **This is a substantial prototype codebase, not yet a feature-complete release app.** The Kotlin Activity currently hosts the GLES renderer; the Rust `egui` shell and AI/file systems are not yet connected to Android UI controls.

## Workspace

- `crates/geometry`: indexed mesh types, validation/normals, UV sphere/cube/cylinder/torus, six sculpt brushes, mirror symmetry, bounded undo/redo, subdivision, Laplacian smoothing, and approximate spatial-clustering decimation.
- `crates/studio-app`: Rust `egui` dark editor shell with brush controls, symmetry, shading selector, primitive/mesh operations, preview, and history controls. It includes shell-level one-finger surface picking/sculpt-or-background orbit, two-finger zoom/pan, and quick two-/three-finger undo/redo routing. It is a library rendered into a host-supplied `egui::Context`; Android touch events are not yet wired to it.
- `crates/asset-io`: bounded OBJ, STL and minimal single-primitive indexed GLB import/export; format-to-geometry conversion; mesh normalization/triangle-budget ingestion; generic async REST submission, polling, cancellable downloads, connection checks and latency reporting. Provider routes/payload schemas are caller-configured; this does not ship validated Tripo/Meshy-specific adapters or UI.
- `crates/renderer-ffi` and `app/src/main/cpp`: C ABI for Rust-generated meshes and a GLES 3 renderer drawing a Rust-created sphere. The current renderer is GLES-only; Vulkan 1.1 is **not implemented**.

## Build and test Rust

Install the toolchain selected by `rust-toolchain.toml`, then run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The Rust workspace has been formatted, linted with strict Clippy, and tested in the build environment. Latest run: **22 tests passed across the app shell, geometry, and asset I/O; no failures**. Gesture handling is covered by code review only; it has not been tested on Android hardware.

## Build Android APK

The CI workflow builds an `arm64-v8a` debug APK. Local builds additionally require Android SDK platform/build-tools 35, NDK `27.2.12479018`, CMake `3.22.1`, Java 17, Gradle 8.9, Rust stable with the `aarch64-linux-android` target, and `cargo-ndk`:

```sh
cargo install cargo-ndk --locked
ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018" gradle :app:assembleDebug
```

The Gradle pre-build step cross-compiles the Rust geometry FFI and CMake links it into the native renderer. **An APK has not been built or installed here** because this environment has no Android SDK/NDK or Gradle. CI is configured to build and upload an APK artifact on GitHub Actions.

## Important scope still outstanding

A release-quality implementation still needs Vulkan 1.1 and an actual EGL/Vulkan surface-selection lifecycle, Android integration of the Rust `egui` UI and touch input, AI drawer/provider adapters and UI-level progress/cancel, Android Storage Access Framework import/export, X-ray/PBR rendering, mesh/renderer synchronization, device profiling on the target phone, and an APK build/install smoke test. The existing C++ GLES path is a renderer proof, not the requested full viewport/editor integration. The clustering decimator is a safe budget reducer, not production QEM and may trade topology/detail for count.

Never commit AI credentials. Supply them at runtime through secure app storage or an injected secret provider; the repository has no API keys.
