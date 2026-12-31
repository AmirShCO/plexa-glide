fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    for path in [
        "resources/glide.rc",
        "resources/glide.manifest",
        "../assets/icons/glide.ico",
        "../assets/icons/protect.ico",
        "../assets/icons/monitor.ico",
        "../assets/icons/off.ico",
        "../assets/icons/calibrate.ico",
        "../assets/icons/error.ico",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    embed_resource::compile("resources/glide.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Windows manifest and icons are required in the application");
}
