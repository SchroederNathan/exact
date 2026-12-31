//! The offline detector and the folders its installed app may read.
use super::{kotlin_literals, local, Result};
use std::path::Path;

pub(super) use local::vision::PACKAGE_ID as ID;
pub(super) const PACKAGE: &str = "exact.modules.exact_vision";

macro_rules! source {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../modules/packages/vision/android/",
            $name
        ))
    };
}
pub(super) const MANIFEST: &str = source!("AndroidManifest.xml");
pub(super) const PROJECT: [(&str, &str); 4] = [
    ("build.gradle", source!("build.gradle")),
    ("settings.gradle", source!("settings.gradle")),
    ("gradle.lockfile", source!("gradle.lockfile")),
    (
        "gradle/verification-metadata.xml",
        source!("gradle/verification-metadata.xml"),
    ),
];
pub(super) const NATIVE: (&str, &str) = (
    "com.google.mlkit:face-detection:16.1.7",
    "jni/arm64-v8a/libface_detector_v2_jni.so",
);

pub(super) fn provider(plan: &exact_plan::Plan) -> Option<&str> {
    local::provider_ids(plan).find(|id| local::provider_interface(id) == ID)
}

fn uses(plan: &exact_plan::Plan, operation: &str) -> bool {
    plan.modules.iter().any(|row| {
        local::provider_interface(plan.str(row.package)) == ID
            && plan.str(row.declared) == operation
    })
}

pub(super) fn faces(plan: &exact_plan::Plan) -> bool {
    uses(plan, "detectFaces")
}

pub(super) fn sources(app: &Path, plan: &exact_plan::Plan) -> Result<Vec<(&'static str, String)>> {
    let folders = kotlin_literals(&local::vision::folders(app)?)?;
    let files = include_str!("../../../hybrid/app/src/main/java/exact/android/images/AppFiles.kt")
        .replacen(
            "package exact.android.images",
            &format!("package {PACKAGE}"),
            1,
        );
    let picture = format!(
        "{}\nprivate val readable = listOf<String>({folders})\n",
        source!("Picture.kt")
    );
    let mut sources = vec![("VisionFiles.kt", files), ("Picture.kt", picture)];
    let (faces, crop, resize) = (
        faces(plan),
        uses(plan, "cropImage"),
        uses(plan, "resizeImage"),
    );
    for (used, name, source) in [
        (faces || resize, "Decode.kt", source!("Decode.kt")),
        (crop || resize, "Copies.kt", source!("Copies.kt")),
        (crop || resize, "Region.kt", source!("Region.kt")),
        (faces, "Faces.kt", source!("Faces.kt")),
        (crop, "Crop.kt", source!("Crop.kt")),
        (resize, "Resize.kt", source!("Resize.kt")),
    ] {
        if used {
            sources.push((name, source.into()));
        }
    }
    Ok(sources)
}
