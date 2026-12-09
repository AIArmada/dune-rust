use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=generated-source.rs");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = root.join("generated-source.rs");
    fs::write(
        output.join("generated.rs"),
        format!(
            "#[path = {:?}] mod generated_source;",
            source.to_str().unwrap()
        ),
    )
    .unwrap();
}
