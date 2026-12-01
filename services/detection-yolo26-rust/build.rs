use std::env;
use std::path::PathBuf;

fn main() {
    let project_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());

    let library_dir = project_dir.join("native").join("install").join("lib");

    println!("cargo:rustc-link-search=native={}", library_dir.display());

    println!("cargo:rustc-link-lib=dylib=ncnn");

    println!("cargo:rerun-if-changed=build.rs");
}
