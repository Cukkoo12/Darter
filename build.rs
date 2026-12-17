// Puts the Darter icon, manifest and version details into darter.exe and
// darterw.exe on Windows, each with its own name and description.
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/darter.ico");
    println!("cargo:rerun-if-changed=assets/darter.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    #[cfg(windows)]
    windows_resources();
    #[cfg(not(windows))]
    cross_resources();
}

/// The two programs: (binary name, description).
const BINS: [(&str, &str); 2] = [
    ("darter", "Darter - fast file copy"),
    ("darterw", "Darter - copy window"),
];

fn rc_text(bin: &str, description: &str) -> String {
    let ver = env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts: Vec<u16> = ver
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(3)
        .map(|s| s.parse().unwrap_or(0))
        .collect();
    parts.resize(4, 0);
    let num = format!("{},{},{},{}", parts[0], parts[1], parts[2], parts[3]);
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("assets")
        .join("darter.ico");
    let icon = icon.display().to_string().replace('\\', "/");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("assets")
        .join("darter.manifest");
    let manifest = manifest.display().to_string().replace('\\', "/");
    format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {num}
PRODUCTVERSION {num}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Musa Turhan"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "{bin}"
      VALUE "LegalCopyright", "Copyright (c) Musa Turhan. MIT License."
      VALUE "OriginalFilename", "{bin}.exe"
      VALUE "ProductName", "Darter"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

fn write_rc(bin: &str, description: &str) -> PathBuf {
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join(format!("{bin}.rc"));
    fs::write(&out, rc_text(bin, description)).unwrap();
    out
}

/// Building on Windows: embed-resource finds rc.exe or windres itself.
#[cfg(windows)]
fn windows_resources() {
    for (bin, description) in BINS {
        let rc = write_rc(bin, description);
        embed_resource::compile_for(&rc, [bin], embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}

/// Building for Windows from Linux or macOS with MinGW: run windres directly.
#[cfg(not(windows))]
fn cross_resources() {
    for (bin, description) in BINS {
        cross_resource(bin, description);
    }
}

#[cfg(not(windows))]
fn cross_resource(bin: &str, description: &str) {
    let rc = write_rc(bin, description);
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj = out_dir.join(format!("{bin}-res.o"));
    let windres = env::var("WINDRES").unwrap_or_else(|_| {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
        format!("{arch}-w64-mingw32-windres")
    });
    let status = std::process::Command::new(&windres)
        .arg("--input")
        .arg(&rc)
        .arg("--output-format=coff")
        .arg("--output")
        .arg(&obj)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bin={bin}={}", obj.display());
        }
        _ => println!("cargo:warning=windres not found ({windres}); {bin}.exe will have no icon"),
    }
}
