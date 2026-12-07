fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/dotabp.rc");
        println!("cargo:rerun-if-changed=assets/dotabp.ico");
        println!("cargo:rerun-if-changed=assets/dotabp.manifest");
        embed_resource::compile("assets/dotabp.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
