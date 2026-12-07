fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/fulcrum.rc");
        println!("cargo:rerun-if-changed=assets/fulcrum.ico");
        println!("cargo:rerun-if-changed=assets/fulcrum.manifest");
        embed_resource::compile("assets/fulcrum.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
