fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("ios") {
        let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../native/ios-warp");
        assert!(dir.join("libhghubwarp.a").is_file(), "iOS native WARP library missing");
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        println!("cargo:rustc-link-lib=resolv");
        println!("cargo:rerun-if-changed={}", dir.join("libhghubwarp.a").display());
    }
    tauri_build::build()
}
