fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/libjpeg-turbo/lib");
    println!("cargo:rustc-link-search=native={}", root.canonicalize().expect("third_party/libjpeg-turbo missing, see CLAUDE.md").display().to_string().trim_start_matches(r"\\?\"));
    println!("cargo:rustc-link-lib=static=turbojpeg-static");
    println!("cargo:rerun-if-changed=build.rs");
}
