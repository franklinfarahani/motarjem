use sha2::{Digest, Sha256};

fn main() {
    let notices = "target/Rust-NOTICES.txt";
    println!("cargo:rerun-if-changed={notices}");
    println!("cargo:rustc-check-cfg=cfg(packaged_notices)");
    if std::path::Path::new(notices).is_file() {
        println!("cargo:rustc-cfg=packaged_notices");
    } else if std::env::var_os("MOTARJEM_REPOSITORY").is_some() {
        panic!("Generate license notices before a release");
    }

    // Pin the external worker to the app build, including for offline imports.
    let bundle = "target/native/caption.zip";
    println!("cargo:rerun-if-changed={bundle}");
    println!("cargo:rerun-if-env-changed=MOTARJEM_REPOSITORY");
    if let Ok(mut file) = std::fs::File::open(bundle) {
        let mut digest = Sha256::new();
        let size = std::io::copy(&mut file, &mut digest).unwrap();
        println!(
            "cargo:rustc-env=MOTARJEM_WORKER_SHA={:x}",
            digest.finalize()
        );
        println!("cargo:rustc-env=MOTARJEM_WORKER_SIZE={size}");
    } else if std::env::var_os("MOTARJEM_REPOSITORY").is_some() {
        panic!("Build the caption worker before a release");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/motarjem.rc");
        println!("cargo:rerun-if-changed=assets/motarjem.ico");
        embed_resource::compile("assets/motarjem.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embed Motarjem's Windows icon");
    }
}
