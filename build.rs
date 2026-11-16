fn main() {
    println!("cargo:rerun-if-changed=assets/DiskSage.rc");
    println!("cargo:rerun-if-changed=assets/DiskSage.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/DiskSage.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
