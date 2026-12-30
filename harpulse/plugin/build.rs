use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    // The factory presets, in the order of their file names.
    println!("cargo::rerun-if-changed=presets");
    let mut files: Vec<PathBuf> = std::fs::read_dir("presets")
        .expect("presets/")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == env!("CARGO_PKG_NAME")))
        .collect();
    // By number: 100 comes after 99.
    files.sort_by_key(|f| {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        (name.split('-').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(u32::MAX), name)
    });
    let mut src = String::from("/// File name and text.\npub static FACTORY: &[(&str, &str)] = &[\n");
    for f in files {
        println!("cargo::rerun-if-changed={}", f.display());
        let path = std::fs::canonicalize(&f).expect("preset path");
        let name = f.file_stem().expect("preset name").to_string_lossy().into_owned();
        writeln!(src, "    ({name:?}, include_str!({path:?})),").expect("write");
    }
    src.push_str("];\n");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("presets.rs"), src).expect("presets.rs");

    aura_build::compile("ui/main.slint").expect("slint compile");
}
