fn main() {
    println!("cargo:rerun-if-changed=icon/Recon.ico");
    println!("cargo:rerun-if-changed=locales");
    #[cfg(windows)]
    {
        use std::{env, fs, path::PathBuf, process::Command};
        let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let version = env::var("CARGO_PKG_VERSION").unwrap();
        // Pre-release suffixes (`0.3.0-rc.1`) are not valid resource numbers.
        let part = |name: &str| env::var(name).unwrap();
        let numbers = format!(
            "{},{},{},0",
            part("CARGO_PKG_VERSION_MAJOR"),
            part("CARGO_PKG_VERSION_MINOR"),
            part("CARGO_PKG_VERSION_PATCH")
        );
        let path = |name: &str| root.join(name).to_string_lossy().replace('\\', "\\\\");
        let rc = format!(
            r#"
#include <windows.h>
1 ICON "{}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Recon"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "Recon"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "recon.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
            path("icon/Recon.ico")
        );
        let source = out.join("recon.rc");
        let resource = out.join("recon.res");
        fs::write(&source, rc).unwrap();
        let status = Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&resource)
            .arg(&source)
            .status()
            .expect("Windows SDK rc.exe must be on PATH");
        assert!(
            status.success(),
            "Windows application resources failed to compile"
        );
        println!("cargo:rustc-link-arg-bin=recon={}", resource.display());
        // GPUI's nested layout/paint traversal needs more than Windows' 1 MiB main stack.
        println!("cargo:rustc-link-arg-bin=recon=/STACK:8388608");
    }
}
