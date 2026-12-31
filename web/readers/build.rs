//! Ship the existing dependency-free Markdown reader inside the publisher.
//! Build it once with the pinned toolchain, never on an app author's machine.
use std::{env, path::PathBuf, process::Command};
fn main() {
    // SAFETY: Cargo passes its jobserver descriptors to the build script.
    // Read them before opening files or starting threads.
    let jobs = unsafe { jobserver::Client::from_env_ext(true) }.client.ok();
    println!("cargo:rerun-if-changed=../../markdown/src");
    println!("cargo:rerun-if-changed=../src/live_reader.rs");
    println!("cargo:rerun-if-changed=../src/markup_tree.rs");
    println!("cargo:rerun-if-changed=../src/read_atoms.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output"));
    let compile = || {
        let mut cmd = Command::new(env::var_os("RUSTC").expect("Cargo compiler"));
        // Keep the source paths embedded in each reader stable.
        cmd.current_dir("..").args([
            "--edition=2021",
            "--target=wasm32-unknown-unknown",
            "-Copt-level=z",
            "-Ccodegen-units=1",
            "-Cstrip=symbols",
            "-Cpanic=abort",
        ]);
        cmd
    };
    let library = out.join("libexact_markdown.rlib");
    assert!(
        compile()
            .args([
                "--crate-name=exact_markdown",
                "--crate-type=rlib",
                "../markdown/src/lib.rs",
                "-o"
            ])
            .arg(&library)
            .status()
            .expect("compile Markdown")
            .success(),
        "Install the workspace wasm32-unknown-unknown target"
    );
    let readers = [
        ("reader", &["reader"][..]),
        ("mapped", &["mapped"]),
        ("editor", &["editor"]),
        ("links", &["editor", "links"]),
        ("moves", &["editor", "moves"]),
        ("handles", &["editor", "moves", "handles"]),
        ("atom-handles", &["editor", "atoms", "moves", "handles"]),
        ("atoms", &["editor", "atoms"]),
        ("atom-moves", &["editor", "atoms", "moves"]),
        ("plain", &["plain", "atoms"]),
        ("read-atoms", &["mapped", "read"]),
        ("editor-read", &["editor", "atoms", "read"]),
        ("moves-read", &["editor", "atoms", "moves", "read"]),
        (
            "handles-read",
            &["editor", "atoms", "moves", "handles", "read"],
        ),
    ];
    let build = |name: &str, parts: &[&str]| {
        let mut host = compile();
        for part in parts {
            host.args(["--cfg", part]);
        }
        assert!(host
            .args(["-Clto=fat", "--crate-type=cdylib", "src/live_reader.rs"])
            .arg("--extern")
            .arg(format!("exact_markdown={}", library.display()))
            .arg("-o")
            .arg(out.join(format!("{name}.wasm")))
            .status()
            .expect("compile Markdown host")
            .success());
    };
    std::thread::scope(|scope| {
        for (name, parts) in readers {
            // Use the build script's own job whenever Cargo has none to spare.
            if let Some(token) = jobs.as_ref().and_then(|j| j.try_acquire().ok().flatten()) {
                let build = &build;
                scope.spawn(move || {
                    let _token = token;
                    build(name, parts);
                });
            } else {
                build(name, parts);
            }
        }
    });
    // The library holds the path it was compiled in, and only the hosts above need it.
    std::fs::remove_file(library).expect("remove the intermediate library");
}
