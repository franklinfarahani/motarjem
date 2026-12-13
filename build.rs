fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/motarjem.rc");
        println!("cargo:rerun-if-changed=assets/motarjem.ico");
        embed_resource::compile("assets/motarjem.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed Motarjem's Windows icon");
    }
}
