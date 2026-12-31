//! Swift sources and defines for reading baked SVGs on UIKit.
use super::{swift_flags::swift_defines, *};

/// Add the reader to the app or ExactVectors module and return its defines.
pub(super) fn reader(
    uikit: &core_archive::UIKitFeatures,
    hooks: &swift_hooks::SwiftHooks,
    shared: bool,
    files: &mut Vec<PathBuf>,
    swift: &mut String,
) -> [(bool, &'static str); 4] {
    let gradients = shared || uikit.vector_gradients;
    let motion = shared || hooks.vector_motion;
    let colours = &hooks.vector_colours;
    files.group("vectors/swift", &["VectorRecord", "VectorView"]);
    files.swift(gradients, "vectors/swift/VectorGradients");
    files.swift(shared || hooks.vector_loops, "vectors/swift/VectorLoops");
    if motion {
        files.group("vectors/swift", &["VectorMotion", "VectorDashes"]);
    }
    if !colours.is_empty() {
        *swift += &system_colours::swift(colours);
    }
    [
        (shared || uikit.vector_clips, "VECTOR_CLIPS"),
        (gradients, "VECTOR_GRADIENTS"),
        (motion, "VECTOR_DASHES"),
        (!colours.is_empty(), "VECTOR_SYSTEM_COLOURS"),
    ]
}

pub(super) fn swift(
    ctx: &swift_link::SwiftLinkInputs<'_>,
    host: Option<&mut Vec<String>>,
) -> Result<PathBuf> {
    let archive = ctx.out.join("libExactVectors.a");
    let mut args = swift_link::optimized_module("ExactVectors", "5", ctx.sdk, ctx.triple);
    args.extend(strings(&["-emit-library", "-static"]));
    if let Some(host) = host {
        let dir = native_views::reuse::sdk_directory(ctx.out, "ExactVectors", host)?;
        swift_link::emit_module(&mut args, &dir, "ExactVectors");
        args.extend(native_views::reuse::cache_flags(ctx.swift_cache_root)?);
    } else {
        swift_link::emit_module(&mut args, ctx.out, "ExactVectors");
    }
    let mut files = Vec::new();
    let mut generated = String::new();
    args.extend(swift_defines(reader(
        &ctx.own.config.uikit,
        &ctx.hooks,
        ctx.shared_host,
        &mut files,
        &mut generated,
    )));
    // In an embedded host, host_defines sets these two.
    args.extend(swift_defines([
        (ctx.shared_host || ctx.hooks.vector_motion, "VECTOR_MOTION"),
        (ctx.shared_host || ctx.hooks.vector_loops, "VECTOR_LOOPS"),
    ]));
    if !generated.is_empty() {
        let path = ctx.out.join("VectorSystemColours.swift");
        fs::write(&path, generated)?;
        files.push(path);
    }
    if ctx.options.development {
        args.extend(strings(&["-D", "VECTOR_SEEDS"]));
    } else {
        args.extend(strings(swift_link::embedded_release_flags()));
    }
    source_paths(&mut args, ctx.swift_cache_root, ctx.sdk);
    super::paths::link_paths(&mut args);
    args.extend(files.iter().map(|file| file.display().to_string()));
    args.extend(["-o".into(), archive.display().to_string()]);
    run_swift(&args, ctx.swift_cache_root)?;
    Ok(archive)
}

#[cfg(test)]
#[path = "vectors_tests.rs"]
mod tests;
