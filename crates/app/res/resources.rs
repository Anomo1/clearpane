use std::path::PathBuf;
use std::process::Command;

pub fn tool(name: &str) -> PathBuf {
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&base).expect("Windows SDK missing").flatten().map(|e| e.path().join("x64").join(name)).filter(|p| p.exists()).collect();
    v.sort();
    v.pop().unwrap_or_else(|| panic!("{name} not found in the Windows SDK"))
}


pub fn resources(out: &str) {
    // Icon, version and the note that this program knows about scaling and long paths.
    println!("cargo:rerun-if-changed=../app/res");
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n = format!("{},0", v.replace('.', ","));
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/");
    std::fs::write(format!("{out}/app.rc"), format!("1 ICON \"{here}/../app/res/clearpane.ico\"\n1 24 \"{here}/../app/res/clearpane.manifest\"\n1 VERSIONINFO\nFILEVERSION {n}\nPRODUCTVERSION {n}\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\nVALUE \"FileDescription\", \"Clearpane\"\nVALUE \"ProductName\", \"Clearpane\"\nVALUE \"FileVersion\", \"{v}\"\nVALUE \"ProductVersion\", \"{v}\"\nEND\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n")).unwrap();
    let r = Command::new(tool("rc.exe")).args(["/nologo", "/fo", &format!("{out}/app.res"), &format!("{out}/app.rc")]).output().unwrap();
    if !r.status.success() { panic!("{}", String::from_utf8_lossy(&r.stdout)); }
    println!("cargo:rustc-link-arg-bins={out}/app.res");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
    // Libraries that are linked in come from System32 only, never from the folder the program lies in.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}
