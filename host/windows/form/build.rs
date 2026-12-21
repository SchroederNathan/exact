#[path = "../manifest.rs"]
mod manifest;

fn main() {
    manifest::main();
    println!("cargo:rerun-if-changed=app.contract");
    let plan = contract::compile(include_str!("app.contract")).expect("compile Profile");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("profile.plan"), plan.encode()).expect("write Profile");
    #[cfg(feature = "note-search")]
    {
        let path = "../../../apps/notes/document/search.contract";
        println!("cargo:rerun-if-changed={path}");
        let search = std::fs::read_to_string(path).expect("read Notes search");
        let plan = contract::compile(&search).expect("compile Notes search");
        std::fs::write(out.join("search.plan"), plan.encode()).expect("write Notes search");
    }
}
