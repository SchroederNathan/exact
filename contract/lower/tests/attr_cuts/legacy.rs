use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "caaa258336bf3b6da0aeacc551c3f634bbccab6f0f00a1400090754f78489f34",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "74e87bb123af8b9a84030fffc2f5ccd83dad65776f3904bb4b96bf8cce220025",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "78abdf36cde01aacb58912d7fee7fd70a6f6774908806419d7b9ba3e9862f1ef",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "af74303623a242412e33c19a98396d93588e87dff38b5359c657effccdc37c14",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "e23ef445e155366a68166737511b1537725826c07e86a51c6315eab5f5d9f77b",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "d0fe02e2a15036552e7bf1174c331b0e411b9b51ff27211acbb9579a1451b0d3",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "f2458d4ee9bcfb8fd45596803a60e50dd027974a3ec218822d9f21a9fb5e6160",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "fad339e9c72733ac5efdd3631501844a1566d5dbcc57c8c4845d6aacc1c854ef",
        ),
    ];
    for mapped in [false, true] {
        let outcomes: Vec<_> = legacy
            .iter()
            .filter_map(|(view, expected)| match lower(view, mapped) {
                Ok(plan) if sha(&plan) == *expected => None,
                Ok(plan) => Some(format!("{view}: {} != {expected}", sha(&plan))),
                Err(errors) => Some(format!("{view}: {errors:?}")),
            })
            .collect();
        assert!(outcomes.is_empty(), "{}", outcomes.join("\n"));
        refused(
            "button \"OK\" -exact-press-opacity-to=0.5",
            "`:active`",
            mapped,
        );
    }
}

#[test]
fn grouped_list_requires_list_style_directly() {
    for style in ["inset-grouped", "grouped", "plain"] {
        let view = format!("list listStyle=\"{style}\"");
        for mapped in [false, true] {
            let plan = lower(&view, mapped).unwrap();
            let row = plan
                .nodes
                .iter()
                .flat_map(|node| node.bindings.iter())
                .map(|id| plan.binding(id))
                .find(|row| row.kind == BindingKind::Prop && row.id == PropId::ListStyle as u16)
                .unwrap();
            assert!(row.written, "{view}");
        }
    }
}

#[test]
fn proposed_replacements_select_different_bindings() {
    for (old, new) in [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "image \"/icon.png\" accent-color=\"red\"",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "image \"symbol:add\" color=\"red\"",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "button \"OK\" accent-color=\"red\"",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "svg width=32 height=32 color=\"red\"",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "button \"OK\" appearance=\"none\"\n      :active\n        opacity=0.5",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "video \"/clip.mp4\" wakelock=\"screen\"",
        ),
    ] {
        for mapped in [false, true] {
            assert_ne!(digest(old, mapped), digest(new, mapped), "{old}\n{new}");
        }
    }
}

#[test]
fn tint_keeps_motion_and_the_shared_and_disabled_values() {
    let source = r#"keyframes Tint
  from -exact-tint-color="red"
  to -exact-tint-color="blue"

style Ink
  -exact-tint-color="red"

component App
  state muted = true
  view
    image "/icon.png" class=Ink disabled=muted transition="-exact-tint-color 1s" animation="Tint 1s"
      :disabled
        -exact-tint-color="gray"
"#;
    for mapped in [false, true] {
        assert_eq!(
            sha(&compile(source, mapped).unwrap()),
            "2abf48abdfd98c5c103b24c1ee7531add879f16bc06abf8ad8e5041d152616cf",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "d13523d0b05e51ae7b573b9ef0ec1a03723f1f33606188867c95e4ad50c2d891",
        ),
        (
            "feOrder",
            "d8bfd323fee4e3367bc5749552bd35eccc818e2da518afff15445fc336f1b2ea",
        ),
        (
            "textX",
            "627df6753466c071fc398d7082b9ad9e97d6ec31eb2c945970354e86a596c51f",
        ),
        (
            "textY",
            "f5c3c028519b157203d4ff6bb05cfad8f449eb3376f92de3b7932a9046438c7f",
        ),
        (
            "textDx",
            "f1410853e54cef2d9098adb2446b25ebce9097bfe3e7bc96c664ceb5a9cb352c",
        ),
        (
            "textDy",
            "9cc9442e127e8b1968e8e54c0e20926665bb7ae267114184e4fc5d3db440a8c9",
        ),
    ];
    let lights = [
        (
            "lightX",
            "13617b5c72657d92e6e25a4aa9a6c1e60a8d09b895a613b814a1d8eaceae7a9e",
        ),
        (
            "lightY",
            "6ddabf2953455e373c0e77eb3405a133f767b1eac833cc27208641328dabc330",
        ),
        (
            "lightZ",
            "f5c63973e912291e3202fb3835953f3776b8aeef222970d0e6ad51b18ab6d788",
        ),
    ];
    for mapped in [false, true] {
        for (old, prior) in text {
            assert_eq!(
                digest(&format!("text \"Words\" {old}=\"2\""), mapped),
                prior,
                "{old}"
            );
        }
        for (old, prior) in lights {
            assert_eq!(digest(&svg("feOffset", old, "2"), mapped), prior, "{old}");
        }
    }
}
