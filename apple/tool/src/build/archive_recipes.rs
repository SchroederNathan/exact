#[cfg(any(unix, test))]
fn rust_archive_args(target: &str, catalogue: &str, package: &str) -> Vec<String> {
    let mut args = rust_archive_in(target, &format!("target/skelios/{catalogue}"), package);
    push_rustflags(&mut args, &session_catalogue_flags(catalogue));
    args
}

// Vector image variants add the vector bridge independently of the canvas image decoder.
fn session_catalogue_flags(catalogue: &str) -> Vec<&'static str> {
    let mut flags = Vec::new();
    catalogue_flags(&mut flags, catalogue, false);
    if catalogue.ends_with("-images") {
        flags.extend(["--cfg", "exact_vector_images"]);
    }
    flags
}

// Both flavors use Cargo's release profile. Only development hosts select this fact.
const IOS_DEVELOPMENT: &str = "exact_ios_development";

fn rust_archive_in(target: &str, directory: &str, package: &str) -> Vec<String> {
    strings(&[
        "rustc",
        "--locked",
        "-p",
        package,
        "--release",
        "--lib",
        "--target",
        target,
        "--crate-type",
        "staticlib",
        "--target-dir",
        directory,
        "--config",
        catalogue::RELEASE_CONFIG,
    ])
}

fn catalogue_flags(flags: &mut Vec<&str>, catalogue: &str, images: bool) {
    let base_catalogue = catalogue.strip_suffix("-images").unwrap_or(catalogue);
    let is_vectors = base_catalogue.starts_with("rust-vectors");
    if is_vectors {
        flags.extend(["--cfg", "exact_vectors"]);
    }
    match base_catalogue {
        "rust-admission" | "rust-vectors-admission" => flags.extend([
            "--cfg",
            "exact_typography",
            "--cfg",
            "exact_native",
            "--cfg",
            "exact_scene_admission",
        ]),
        "rust-native" | "rust-vectors-native" => {
            flags.extend(["--cfg", "exact_typography", "--cfg", "exact_native"])
        }
        "rust-typography" | "rust-vectors-typography" => {
            flags.extend(["--cfg", "exact_typography"])
        }
        _ if images => flags.extend(["--cfg", "exact_typography"]),
        _ => {}
    }
    if images {
        flags.extend(["--cfg", "exact_canvas_images"]);
        if is_vectors {
            flags.extend(["--cfg", "exact_vector_images"]);
        }
    }
}

fn push_rustflags(args: &mut Vec<String>, flags: &[&str]) {
    if !flags.is_empty() {
        args.push("--config".into());
        args.push(format!("build.rustflags=['{}']", flags.join("','")));
    }
}

#[cfg(test)]
#[test]
fn both_sdk_catalogues_declare_fifty_archives() {
    assert_eq!(archive_recipes(true).len(), 50, "simulator");
    assert_eq!(archive_recipes(false).len(), 50, "device");
}

#[cfg(any(unix, test))]
fn archive_recipes(simulator: bool) -> Vec<Vec<String>> {
    let mut recipes = vectors::archive_recipes(simulator);
    let target = catalogue::target(simulator);

    let native = [
        "transport",
        "session",
        "images",
        "inputs",
        "image-reports",
        "shown",
        "images-shown",
    ];
    let typography = [
        "session",
        "images",
        "image-reports",
        "shown",
        "images-shown",
    ];
    let plain = [
        "images",
        "inputs",
        "transport",
        "session",
        "image-reports",
        "shown",
        "images-shown",
    ];
    for (catalogue, packages) in [
        ("rust-native", native.as_slice()),
        ("rust-admission", native.as_slice()),
        ("rust-typography", typography.as_slice()),
        ("rust", plain.as_slice()),
    ] {
        for package in packages {
            let name = format!("exact-apple-{package}");
            recipes.push(rust_archive_args(target, catalogue, &name));
        }
    }
    recipes
}
