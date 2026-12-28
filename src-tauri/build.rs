fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        use std::process::Command;
        let out = std::env::var("OUT_DIR").unwrap();
        let arch = if std::env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "aarch64" {
            "arm64"
        } else {
            "x86_64"
        };
        let obj = format!("{out}/carbon.o");
        println!("cargo:rerun-if-changed=src/mac.m");
        assert!(Command::new("clang")
            .args([
                "-arch",
                arch,
                "-mmacosx-version-min=13.0",
                "-fobjc-arc",
                "-fblocks",
                "-c",
                "src/mac.m",
                "-o",
                &obj
            ])
            .status()
            .unwrap()
            .success());
        println!("cargo:rustc-link-arg={obj}");
        for lib in [
            "AppKit",
            "Carbon",
            "ServiceManagement",
            "UniformTypeIdentifiers",
            "CoreGraphics",
            "Foundation",
        ] {
            println!("cargo:rustc-link-lib=framework={lib}");
        }
    }
    tauri_build::build()
}
