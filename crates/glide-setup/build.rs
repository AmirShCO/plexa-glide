fn main() {
    println!("cargo:rerun-if-env-changed=GLIDE_SETUP_PAYLOAD");
    println!("cargo:rustc-check-cfg=cfg(packaged)");
    if let Some(dir) = std::env::var_os("GLIDE_SETUP_PAYLOAD") {
        let root = std::path::PathBuf::from(dir).canonicalize().unwrap();
        for (name, file) in [("APP", "Plexa.Glide.exe"), ("NOTICES", "Notices.txt")] {
            let path = root.join(file);
            assert!(path.is_file(), "Missing {}", path.display());
            println!("cargo:rerun-if-changed={}", path.display());
            println!("cargo:rustc-env=GLIDE_{name}={}", path.display());
        }
        println!("cargo:rustc-cfg=packaged");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for file in ["setup.rc", "setup.manifest", "../../assets/icons/glide.ico"] {
            println!("cargo:rerun-if-changed={file}");
        }
        embed_resource::compile("setup.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Setup resources");
    }
}
