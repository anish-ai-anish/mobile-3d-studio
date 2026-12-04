plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.mobile3dstudio"
    compileSdk = 35
    ndkVersion = "27.2.12479018"

    defaultConfig {
        applicationId = "com.mobile3dstudio"
        minSdk = 23
        targetSdk = 35
        versionCode = 1
        versionName = "1.0"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
        externalNativeBuild {
            cmake {
                cppFlags += listOf("-std=c++17", "-Wall", "-Wextra")
            }
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }
}

val buildRustFfi by tasks.registering(Exec::class) {
    group = "build"
    description = "Cross-compiles the Rust geometry C ABI for Android arm64-v8a + x86_64."
    workingDir(rootProject.projectDir)
    commandLine("cargo", "ndk", "-t", "arm64-v8a", "-t", "x86_64", "-o", "${projectDir}/src/main/jniLibs", "build", "--release", "-p", "studio-renderer-ffi")
}

tasks.named("preBuild").configure { dependsOn(buildRustFfi) }
