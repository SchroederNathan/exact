//! The WebAssembly module that a worker of the page runs for a provider written in Rust
//! (LLP 1172.008.003 D3).
use super::build::{self, Provider};
use crate::{codegen, local, ModuleSchema, Target};
use std::{collections::BTreeSet, fs, path::Path};

const WASM: &str = include_str!("../../../../rust-runtime/wasm.rs");
const DECODER: &str = include_str!("../../../../rust-runtime/decoder.rs");
const TARGET: &str = "wasm32-unknown-unknown";
/// WebAssembly memory does not shrink, and this one lasts as long as the session.
pub const MEMORY: u64 = 256 << 20;
/// The import by which a script in `web/` runs the Rust provider of its module.
pub const IMPORT: &str = "exact:rust";

const ENTRY: &str = r#"#[allow(dead_code)]
mod api;
#[path = "ModuleSource"]
mod implementation;
mod json;
#[allow(dead_code)]
mod module;
#[allow(dead_code)]
mod picture;
mod wasm;

thread_local! {
    static SESSION: std::cell::RefCell<wasm::Session<api::Provider>> =
        const { std::cell::RefCell::new(wasm::Session::new()) };
}

#[unsafe(no_mangle)]
extern "C" fn exact_input(length: usize) -> *mut u8 {
    SESSION.with_borrow_mut(|session| session.input(length))
}

#[unsafe(no_mangle)]
extern "C" fn exact_call(name: usize) -> bool {
    SESSION.with_borrow_mut(|session| session.call(name))
}

#[unsafe(no_mangle)]
extern "C" fn exact_output() -> *const u8 {
    wasm::output().0
}

#[unsafe(no_mangle)]
extern "C" fn exact_output_length() -> usize {
    wasm::output().1
}
"#;

/// The entry of a module that only decodes pictures. The provider's functions are never called, so
/// the linker leaves out what only they use.
const PICTURES: &str = r#"#[allow(dead_code)]
mod api;
mod decoder;
#[path = "ModuleSource"]
mod implementation;
#[allow(dead_code)]
mod json;
#[allow(dead_code)]
mod module;
mod picture;

const DECODE: Option<picture::ImageDecoder> = <api::Provider as api::Operations>::IMAGE_DECODER;
static MARK: [[u8; MarkLength]; DECODE.is_some() as usize] = [*b"DecoderMark"; DECODE.is_some() as usize];

#[unsafe(no_mangle)]
extern "C" fn exact_input(length: usize) -> *mut u8 {
    decoder::input(length)
}

#[unsafe(no_mangle)]
extern "C" fn exact_decode(width: u32, height: u32) {
    if let Some(decode) = DECODE {
        decoder::run(decode, width, height);
    }
}

#[unsafe(no_mangle)]
extern "C" fn exact_answer() -> *const decoder::Answer {
    decoder::answer()
}

/// Keeps the mark in the module.
#[unsafe(no_mangle)]
extern "C" fn exact_mark() -> *const [u8; MarkLength] {
    MARK.as_ptr()
}
"#;
/// The build finds it in a module that has a decoder, so it need not run the module.
const MARK: &str = "exact: this module sets IMAGE_DECODER";

/// Whether a script in `web/` of the module under `root` names [`IMPORT`].
pub fn imported(root: &Path) -> Result<bool, String> {
    let mut files = BTreeSet::new();
    let folder = root.join(Target::Web.as_str());
    if root.join(super::ENTRY).is_file() && folder.is_dir() {
        super::tree(&folder, &mut files, 0, &super::generated)?;
    }
    for file in files.iter().filter(|file| file.is_file()) {
        let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        if String::from_utf8_lossy(&bytes).contains(IMPORT) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Compile the provider of `app` that `schema` declares. `cache` belongs to the app.
pub fn build(schema: &ModuleSchema, app: &Path, cache: &Path) -> Result<Vec<u8>, String> {
    // The web has no files, so `Context` has no folder for them.
    let folder = ["--cfg", "exact_web"].map(String::from);
    let stage = super::desktop::PREFIX;
    compile(
        schema,
        app,
        cache,
        (stage, ENTRY, ("wasm.rs", WASM)),
        &folder,
    )
}

/// Compile the `IMAGE_DECODER` of that provider alone. The page never calls the provider's functions,
/// so they can name the folder of the app's data, as on other hosts.
pub fn build_decoder(schema: &ModuleSchema, app: &Path, cache: &Path) -> Result<Vec<u8>, String> {
    let entry = PICTURES
        .replace("MarkLength", &MARK.len().to_string())
        .replace("DecoderMark", MARK);
    let source = ("decoder.rs", DECODER);
    let module = compile(schema, app, cache, ("exact_decoder_", &entry, source), &[])?;
    let mut parts = module.windows(MARK.len());
    if !parts.any(|bytes| bytes == MARK.as_bytes()) {
        let slug = local::slug(&schema.package_id)?;
        return Err(format!(
            "modules/{slug}/{} sets no IMAGE_DECODER for the web. If a #[cfg] is above it, add target_family = \"wasm\" there",
            super::ENTRY
        ));
    }
    Ok(module)
}

fn compile(
    schema: &ModuleSchema,
    app: &Path,
    cache: &Path,
    (prefix, entry, source): (&str, &str, (&str, &str)),
    arguments: &[String],
) -> Result<Vec<u8>, String> {
    let slug = local::slug(&schema.package_id)?;
    let api = codegen::generate_rust_provider(schema, Target::Web)
        .map_err(|error| format!("{error}. Answer it in modules/{slug}/web/ without {IMPORT}"))?;
    let module = app.join("modules").join(slug);
    let provider = Provider::new(module.join("rust"), super::inputs(&module)?)?;
    let built = provider.build(&build::Library {
        // Not the slug alone, because Cargo's folder beside this one is `target`.
        stage: &cache.join(format!("{prefix}{slug}")),
        target: TARGET,
        kind: "cdylib",
        entry,
        sources: &[
            ("api.rs", &api),
            ("json.rs", build::JSON),
            ("later.rs", build::LATER),
            ("module.rs", build::MODULE),
            ("picture.rs", build::PICTURE),
            source,
        ],
        variables: &[
            ("CARGO_PROFILE_RELEASE_STRIP", "symbols".as_ref()),
            ("CARGO_PROFILE_RELEASE_LTO", "fat".as_ref()),
            ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1".as_ref()),
        ],
        arguments: &[&[format!("-Clink-arg=--max-memory={MEMORY}")], arguments].concat(),
    })?;
    fs::read(&built).map_err(|e| format!("{}: {e}", built.display()))
}
