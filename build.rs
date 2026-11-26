use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/evoice.rc");
    println!("cargo:rerun-if-changed=assets/evoice.ico");

    let resource = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("evoice.res");
    let status = Command::new("rc.exe")
        .current_dir("assets")
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg("evoice.rc")
        .status()
        .expect("run rc.exe from the MSVC build environment");
    assert!(status.success(), "rc.exe failed to compile the EVoice icon");
    println!("cargo:rustc-link-arg-bin=evoice={}", resource.display());
}
