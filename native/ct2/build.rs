use std::{env, fs, path::PathBuf};

fn main() {
    let target = env::var("TARGET").unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let base = PathBuf::from("../../target/native");
    let dll = base.join("runtime/ctranslate2.dll");
    assert!(dll.exists(), "Run pwsh -File native/prepare.ps1 first");
    // The upstream Windows distribution ships the DLL without its MSVC import library.
    let tool = |name| cc::windows_registry::find(&target, name).expect("MSVC tools required");
    let symbols = tool("dumpbin.exe")
        .arg("/exports")
        .arg(&dll)
        .output()
        .unwrap();
    assert!(symbols.status.success());
    let mut def = String::from("LIBRARY ctranslate2.dll\nEXPORTS\n");
    for line in String::from_utf8_lossy(&symbols.stdout).lines() {
        if let Some(s) = line
            .split_ascii_whitespace()
            .nth(3)
            .filter(|s| s.starts_with('?'))
        {
            def.push_str(s);
            def.push('\n');
        }
    }
    fs::write(out.join("ct2.def"), def).unwrap();
    assert!(
        tool("lib.exe")
            .current_dir(&out)
            .args([
                "/nologo",
                "/machine:x64",
                "/def:ct2.def",
                "/out:ctranslate2.lib"
            ])
            .status()
            .unwrap()
            .success()
    );
    cxx_build::bridge("src/lib.rs")
        .file("src/bridge.cc")
        .include(base.join("include"))
        .include("src")
        .std("c++17")
        .flag("/EHsc")
        .flag("/bigobj")
        .define("NOMINMAX", None)
        .define("_ITERATOR_DEBUG_LEVEL", "0")
        .compile("ct2_bridge");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=dylib=ctranslate2");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed={}", dll.display());
    println!("cargo:rerun-if-changed=../../target/native/include");
}
