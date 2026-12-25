// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Gives the DLL its version information (what Explorer shows, and what code
//! signing checks: the product name and version must match the app's).

fn main() {
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    #[cfg(windows)]
    build_directshow();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let version = std::env::var("CARGO_PKG_VERSION").expect("version");
    let numbers: Vec<&str> = version.split(['.', '-', '+']).take(3).collect();
    let numeric = format!("{},0", numbers.join(","));
    // No #include: numeric constants keep rc.exe off the SDK headers.
    // 0x40004 is VOS_NT_WINDOWS32, 0x2 is VFT_DLL.
    let rc = format!(
        r#"1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x2
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "The NectarLink contributors"
      VALUE "FileDescription", "NectarLink virtual camera"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "nectarlink_vcam"
      VALUE "LegalCopyright", "GPL-3.0-or-later"
      VALUE "OriginalFilename", "nectarlink_vcam.dll"
      VALUE "ProductName", "NectarLink"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let rc_path = out.join("nectarlink_vcam.rc");
    if std::fs::read_to_string(&rc_path).ok().as_deref() != Some(rc.as_str()) {
        std::fs::write(&rc_path, rc).expect("write resource script");
    }
    embed_resource::compile_for_cdylib(&rc_path, embed_resource::NONE)
        .manifest_optional()
        .expect("compile resources");
}

#[cfg(windows)]
fn build_directshow() {
    let base = std::path::Path::new("../../third_party/directshow-baseclasses");
    println!("cargo:rerun-if-changed={}", base.display());
    println!("cargo:rerun-if-changed=src/directshow.cpp");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .define("UNICODE", None)
        .define("_UNICODE", None)
        .define("_CRT_SECURE_NO_WARNINGS", None)
        .include(base)
        .warnings(false)
        .file("src/directshow.cpp");
    for source in [
        "amextra",
        "amfilter",
        "amvideo",
        "arithutil",
        "combase",
        "ctlutil",
        "dllsetup",
        "mtype",
        "refclock",
        "schedule",
        "source",
        "wxlist",
        "wxutil",
    ] {
        build.file(base.join(format!("{source}.cpp")));
    }
    build.compile("nectarlink_directshow");
    for library in ["strmiids", "uuid", "winmm", "oleaut32", "ole32", "user32"] {
        println!("cargo:rustc-link-lib={library}");
    }
}
