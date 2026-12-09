#[path = "resources.rs"]
mod res;
fn main() { res::resources(&std::env::var("OUT_DIR").unwrap()); }
