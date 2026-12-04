cmake_minimum_required(VERSION 3.22.1)
project(studio_renderer LANGUAGES CXX)

add_library(studio_renderer SHARED native_renderer.cpp)
target_compile_features(studio_renderer PRIVATE cxx_std_17)
target_compile_options(studio_renderer PRIVATE -Wall -Wextra -Werror=return-type)

set(RUST_GEOMETRY_FFI "${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}/libstudio_geometry_ffi.so")
if(NOT EXISTS "${RUST_GEOMETRY_FFI}")
    message(FATAL_ERROR "Rust geometry FFI not found at ${RUST_GEOMETRY_FFI}; run the buildRustFfi Gradle task first")
endif()
add_library(studio_geometry_ffi SHARED IMPORTED GLOBAL)
set_target_properties(studio_geometry_ffi PROPERTIES IMPORTED_LOCATION "${RUST_GEOMETRY_FFI}")
target_link_libraries(studio_renderer PRIVATE studio_geometry_ffi GLESv3 log android)
