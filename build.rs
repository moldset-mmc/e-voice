use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/evoice.rc");
    println!("cargo:rerun-if-changed=assets/evoice.ico");
    println!("cargo:rerun-if-changed=assets/evectum.ico");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let resource = out_dir.join("evoice.res");
    let script = out_dir.join("evoice.rc");
    let version = env!("CARGO_PKG_VERSION");
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env!("CARGO_PKG_VERSION_PATCH");
    let icon = fs::read_to_string("assets/evoice.rc").expect("read the EVoice resource script");
    fs::write(
        &script,
        format!(
            r#"{icon}
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "EVoice\0"
            VALUE "OriginalFilename", "evoice.exe\0"
            VALUE "ProductName", "EVoice\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        ),
    )
    .expect("write the EVoice version resource");

    let status = Command::new("rc.exe")
        .current_dir("assets")
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg(&script)
        .status()
        .expect("run rc.exe from the MSVC build environment");
    assert!(
        status.success(),
        "rc.exe failed to compile EVoice resources"
    );
    println!("cargo:rustc-link-arg-bin=evoice={}", resource.display());
}
