fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/dbt.rc");
        println!("cargo:rerun-if-changed=assets/dbt.ico");
        // Note: gpui 0.3.0 embeds the application RT_MANIFEST (PerMonitorV2, asInvoker,
        // SegmentHeap, Common-Controls 6.0) via its `windows-manifest` feature.
        // dbt.rc supplies the ICON and VERSIONINFO resources without duplicating RT_MANIFEST.
        embed_resource::compile("assets/dbt.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
