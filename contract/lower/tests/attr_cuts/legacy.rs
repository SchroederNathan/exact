use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "0074738d3dcf8f6007e131ffcb4c5bbc9993e836ebd3f3e4e2cb3dd7b56c2685",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "9aa7e4894869ccfcfbae6db45e1ea505b24ac6d51ce037e6d6a0b07dda4a5d2c",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "dcf4ec1344e237aab9af1ad1b8b29f749e2af4dbc0a751cd20c54cbcee816484",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "d1080eb906143d66df4ed56613576e9fee7e9cb3d862d3cc2e30cb86e063f1ca",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "b675861099aa374b9a7800b10bde9be6627b5ba9a3e54d2271167147af32f223",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "f96d06f7dafba19dd30ee269cc65c18bcab2c1f66b298d4da9ca5d0bbc0af8d4",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "2943a4eb798493208f899141d9e0e2a16322366291882b94bca87e1f1f8cfd35",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "9e472f7cc93923e66c7f8c446b28d70ed55ba2e1b91bb928fa66a3be3000f0b9",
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
            "6b179f9bb537ad5c0598901b7ec83cb9c27b2e9f7b17ec22350328a82ab8835f",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "5858547951d7501f3b9d52b2f239afede16ad98c5650a168e264cc2e0c38a5ff",
        ),
        (
            "feOrder",
            "e929b5486d458169589c63db0f5cb3c52437abf65999f12f56f125b68a25b393",
        ),
        (
            "textX",
            "2adc8b212625bedcc6067ed6745fa34e0820ce49be7735e66c431be67045500b",
        ),
        (
            "textY",
            "2d8a07f9f7c5746f565dcdcdc091f163ea002bea347e9ae284fef86fa1098f50",
        ),
        (
            "textDx",
            "e26a5703d85dbb264ff8a5316afa95081739779a2fe90243213fb5dde2d66486",
        ),
        (
            "textDy",
            "f51793cfbc2cb11981235a20ef3fc314fd866f8e51ae49c845aea03d856f26df",
        ),
    ];
    let lights = [
        (
            "lightX",
            "a6e1d58c62215c395f02ed641789ac313235df7b65bdec0c795c5b61ae26f962",
        ),
        (
            "lightY",
            "b2d827c4ff76add68ce6870bd57d031c01ec41d4b65f847319df5df2f6cbaf69",
        ),
        (
            "lightZ",
            "29ea48057ae92a0dbb2fa156beeac9a292f1ad88d60333020c2b2545db29ebd3",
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
