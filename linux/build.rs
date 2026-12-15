//! Native builds for Linux. No network access or system-wide ORT install needed.
use std::{env, os::unix::fs::symlink, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let result = command
        .status()
        .unwrap_or_else(|e| panic!("Cannot run {command:?}: {e}"));
    assert!(result.success(), "Build failed: {command:?}");
}

fn main() {
    for key in ["ORT_ROOT", "CXX", "AR"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    for file in ["engine/engine.cpp", "engine/engine.h"] {
        println!("cargo:rerun-if-changed={file}");
    }
    let sdk = PathBuf::from(env::var_os("ORT_ROOT").expect(
        "Set ORT_ROOT to the extracted ONNX Runtime Linux 1.23.2 SDK for this architecture",
    ))
    .canonicalize()
    .expect("Cannot locate ORT_ROOT");
    let include = sdk.join("include");
    let lib = sdk.join("lib");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let obj = output.join("engine.o");
    println!("cargo:rerun-if-changed={}", include.display());
    println!("cargo:rerun-if-changed={}", lib.display());

    // Cargo adds OUT_DIR to the test executable's loader search path. Expose
    // the two ORT link names there, never an absolute RUNPATH in the product.
    for name in ["libonnxruntime.so", "libonnxruntime.so.1"] {
        let real = lib.join(name).canonicalize().expect("Missing ORT library");
        let link = output.join(name);
        if link.is_symlink() {
            std::fs::remove_file(&link).expect("Cannot update ORT symlink");
        }
        symlink(real, link).expect("Cannot stage local ORT link");
    }
    run(
        Command::new(env::var_os("CXX").unwrap_or_else(|| "c++".into()))
            .args([
                "-std=c++17",
                "-O3",
                "-Wall",
                "-Wextra",
                "-fPIC",
                "-fvisibility=hidden",
                "-fstack-protector-strong",
                "-isystem",
            ])
            .arg(include)
            .args(["-c", "engine/engine.cpp", "-o"])
            .arg(&obj),
    );
    run(
        Command::new(env::var_os("AR").unwrap_or_else(|| "ar".into()))
            .arg("crs")
            .arg(output.join("libevoice_engine.a"))
            .arg(obj),
    );
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-lib=static=evoice_engine");
    println!("cargo:rustc-link-lib=dylib=onnxruntime");
    println!("cargo:rustc-link-lib=dylib=stdc++");
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/lib");
}
