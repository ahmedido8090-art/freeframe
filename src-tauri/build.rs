fn main() {
    glass_module();
    tauri_build::build()
}

/// Compiles the small C++ module that styles Windows' own interface (see
/// payload/glass.cpp). The program carries it inside itself.
fn glass_module() {
    println!("cargo:rerun-if-changed=payload/glass.cpp");
    println!("cargo:rerun-if-changed=payload/glass.def");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let root = std::env::current_dir().expect("a working folder");
    let compiler = cc::Build::new().cpp(true).get_compiler();
    let status = compiler
        .to_command()
        .args(["/nologo", "/LD", "/EHsc", "/std:c++20", "/O2", "/MT", "/DUNICODE", "/D_UNICODE"])
        .arg(root.join("payload/glass.cpp"))
        .arg(format!("/Fo{}", out.join("glass.obj").display()))
        .arg(format!("/Fe{}", out.join("glass.dll").display()))
        .args(["/link", "/Brepro"])
        .arg(format!("/DEF:{}", root.join("payload/glass.def").display()))
        .status()
        .expect("the C++ compiler runs");
    assert!(status.success(), "payload/glass.cpp did not compile");
}
