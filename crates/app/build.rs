use std::process::Command;
#[path = "res/resources.rs"]
mod res;
use res::{resources, tool};

fn main() {
    println!("cargo:rerun-if-changed=src/shaders.hlsl");
    println!("cargo:rerun-if-changed=build.rs");
    let out = std::env::var("OUT_DIR").unwrap();
    let src = std::fs::read_to_string("src/shaders.hlsl").unwrap();
    resources(&out);
    // Entry points are marked with "// entry <profile>" on the line before.
    let mut profile = None;
    for line in src.lines() {
        if let Some(p) = line.strip_prefix("// entry ") { profile = Some(p.trim().to_string()); continue; }
        let Some(p) = profile.take() else { continue };
        let name = line.split('(').next().unwrap().split_whitespace().last().unwrap();
        let r = Command::new(tool("fxc.exe")).args(["/nologo", "/O3", "/WX", "/T", &p, "/E", name, "/Fo", &format!("{out}/{name}.cso"), "src/shaders.hlsl"]).output().unwrap();
        if !r.status.success() { panic!("{}\n{}", name, String::from_utf8_lossy(&r.stderr)); }
    }
}
