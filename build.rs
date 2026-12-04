use std::path::PathBuf;
use std::process::Command;

const RC: &str = r#"
1 ICON "assets/icon.ico"

1 VERSIONINFO
FILEVERSION 1,1,0,0
PRODUCTVERSION 1,1,0,0
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "080404B0"
    BEGIN
      VALUE "FileDescription", "Pearl TNT Calculator"
      VALUE "FileVersion", "1.1.0.0"
      VALUE "InternalName", "pearl-tnt-calculator"
      VALUE "OriginalFilename", "pearl-tnt-calculator.exe"
      VALUE "ProductName", "Pearl TNT Calculator 1.1.0"
      VALUE "ProductVersion", "1.1.0.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x804, 1200
  END
END
"#;

fn main() {
    println!("cargo:rerun-if-env-changed=PEARL_LITE");
    println!("cargo:rustc-check-cfg=cfg(pearl_lite)");
    if std::env::var_os("PEARL_LITE").is_some() {
        println!("cargo:rustc-cfg=pearl_lite");
    }

    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let is_gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if !is_gnu {
        // the msvc toolchain can't run windres; icon resource is optional there
        println!("cargo:warning=icon resource is only wired up for the gnu toolchain");
        return;
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = out.join("app.rc");
    std::fs::write(&rc_path, RC).expect("write app.rc");

    let obj = out.join("app_icon.o");
    let status = Command::new("windres")
        .arg("-O")
        .arg("coff")
        .arg("-i")
        .arg(&rc_path)
        .arg("-o")
        .arg(&obj)
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", obj.display());
        }
        Ok(s) => println!("cargo:warning=windres exited with {s}"),
        Err(e) => println!("cargo:warning=could not run windres ({e}); exe will have no icon"),
    }
}
