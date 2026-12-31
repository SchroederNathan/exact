#![cfg(target_os = "macos")]

//! Whole-box clips with square corners or one circular radius can use the layer's bounds.
//! A shape mask can cost an offscreen pass on every frame the view moves.

use super::solid_direct_corner_radius::{compile_scene_with_defines, compile_swift, BOX_HOST};
use exact_apple_tool::root;
use std::fs;
use std::process::{Command, Output};

#[test]
fn whole_box_clip_uses_the_layer_bounds() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let style = root().join("apple/swift/Style.swift");
    let bin = temp.path().join("bounds_clip");
    fs::write(
        &harness,
        [
            BOX_HOST,
            r#"
final class GlyphText: UIView {}
func isGlyphTextHook(_: SessionView, _ view: UIView) -> Bool { view is GlyphText }
@main @MainActor struct Probe {
  static func paint(_ r: [(Float, Float)]) -> ExactScenePaint {
    var p = ExactScenePaint()
    (p.background_light, p.background_dark) = (0x153f6aff, 0x153f6aff)
    (p.top_left_x, p.top_left_y, p.top_right_x, p.top_right_y) = (r[0].0, r[0].1, r[1].0, r[1].1)
    (p.bottom_right_x, p.bottom_right_y) = (r[2].0, r[2].1)
    (p.bottom_left_x, p.bottom_left_y) = (r[3].0, r[3].1)
    return p
  }
  static func main() {
    let host = SessionView()
    let scene = host.snapshot!
    let box = SceneBox(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    box.host = host
    box.tag = 1
    host.views[1] = box
    host.addSubview(box)
    var node = ExactSceneNode()
    node.node = 1
    node.width = 120
    node.height = 80
    scene.nodes[1] = node
    var clip = ExactSceneClipRect()
    (clip.width, clip.height) = (120, 80)
    scene.clips[1] = clip
    let all: CACornerMask = [
      .layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMaxXMaxYCorner, .layerMinXMaxYCorner,
    ]
    func bounded(_ radius: CGFloat, _ corners: CACornerMask, _ step: String) {
      let l = box.layer
      guard l.mask == nil, l.masksToBounds, l.cornerRadius == radius,
        radius == 0 || (l.maskedCorners == corners && l.cornerCurve == .circular)
      else {
        fputs("whole-box clip kept a shape mask: \(step)", stderr)
        exit(2)
      }
    }
    func shaped(_ step: String) {
      guard box.layer.mask is CAShapeLayer, !box.layer.masksToBounds,
        box.layer.maskedCorners == all, box.layer.cornerRadius == 0
      else {
        fputs("shape clip lost its mask: \(step)", stderr)
        exit(3)
      }
    }
    host.style(1)
    bounded(0, all, "square")
    scene.paints[1] = paint(Array(repeating: (16, 16), count: 4))
    host.style(1)
    bounded(16, all, "uniform")
    scene.paints[1] = paint([(15, 15), (0, 0), (15, 15), (0, 0)])
    host.style(1)
    bounded(15, [.layerMinXMinYCorner, .layerMaxXMaxYCorner], "two corners")
    // Only the two rounded corners exclude the child.
    let child = UIControl(frame: box.bounds)
    box.addSubview(child)
    for (point, hits) in [
      (CGPoint(x: 1, y: 1), false), (CGPoint(x: 119, y: 1), true),
      (CGPoint(x: 119, y: 79), false), (CGPoint(x: 1, y: 79), true),
      (CGPoint(x: 60, y: 40), true),
    ] where (box.hitTest(point, with: nil) === child) != hits {
      fputs("cut corner hit: \(point)", stderr)
      exit(5)
    }
    child.removeFromSuperview()
    scene.paints[1] = paint([(41, 41), (0, 0), (0, 0), (0, 0)])
    host.style(1)
    shaped("one corner exceeds half the height")
    scene.paints[1] = paint([(10, 10), (20, 20), (10, 10), (10, 10)])
    host.style(1)
    shaped("unequal radii")
    scene.paints[1] = paint(Array(repeating: (10, 20), count: 4))
    host.style(1)
    shaped("elliptical radii")
    scene.paints[1] = paint(Array(repeating: (16, 16), count: 4))
    (clip.x, clip.width) = (4, 112)
    scene.clips[1] = clip
    host.style(1)
    shaped("inset clip")
    scene.paints[1] = nil
    (clip.x, clip.width) = (0, 119.9375)
    scene.clips[1] = clip
    host.style(1)
    shaped("one sixteenth inset at the trailing edge")
    scene.paints[1] = paint([(16, 16), (0, 0), (16, 16), (0, 0)])
    (clip.x, clip.width) = (0, 120)
    scene.clips[1] = clip
    host.style(1)
    bounded(16, [.layerMinXMinYCorner, .layerMaxXMaxYCorner], "back to the whole box")
    scene.clips[1] = nil
    scene.paints[1] = paint(Array(repeating: (16, 16), count: 4))
    host.style(1)
    guard box.layer.mask == nil, !box.layer.masksToBounds, box.layer.maskedCorners == all,
      box.layer.cornerRadius == 16
    else {
      fputs("removed clip still clips", stderr)
      exit(4)
    }
    // Clip rectangles come in sixteenths of a point; frames come in device pixels.
    scene.paints[1] = nil
    (node.width, node.height) = (56 / 3, 56 / 3)
    scene.nodes[1] = node
    (clip.width, clip.height) = (18.6875, 18.6875)
    scene.clips[1] = clip
    host.style(1)
    bounded(0, all, "quantized clip")
    // A paragraph of glyphs clips the same way. A list of cut names has one on every row.
    let text = GlyphText(frame: .zero)
    (host.views[2], scene.clips[2]) = (text, clip)
    node.node = 2
    scene.nodes[2] = node
    host.style(2)
    guard text.layer.mask == nil, text.layer.masksToBounds, text.layer.cornerRadius == 0 else {
      fputs("whole-box clip kept a shape mask: text", stderr)
      exit(2)
    }
    scene.clips[2] = nil
    host.style(2)
    guard !text.layer.masksToBounds else {
      fputs("removed clip still clips: text", stderr)
      exit(4)
    }
  }
}
"#,
        ]
        .concat(),
    )
    .unwrap();
    compile_swift(&[&style, &harness], &bin, true);
    let run = Command::new(&bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let source = fs::read_to_string(style).unwrap();
    let seeded = source.replacen("if boundsClipping {", "if view is UILabel {", 1);
    assert_ne!(source, seeded);
    let path = temp.path().join("Masked.swift");
    fs::write(&path, seeded).unwrap();
    compile_swift(&[&path, &harness], &bin, true);
    let run = Command::new(&bin).output().unwrap();
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("whole-box clip kept a shape mask"));
    let seeded = source.replacen("?? inBoundsClipCutout(view, point)", "?? false", 1);
    assert_ne!(source, seeded);
    fs::write(&path, seeded).unwrap();
    compile_swift(&[&path, &harness], &bin, true);
    let run = Command::new(&bin).output().unwrap();
    assert_eq!(run.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&run.stderr).contains("cut corner hit"));
}

#[test]
fn a_shelf_paints_past_its_port_without_taking_the_parents_drag() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("ShelfProbe.swift");
    let style = root().join("apple/swift/Style.swift");
    let paint = root().join("apple/clip/ScrollPaint.swift");
    let bin = temp.path().join("shelf");
    fs::write(
        &harness,
        [
            BOX_HOST,
            r#"
func scrollPaintMargin(_ scene: Snapshot, _ id: UInt32) -> CGSize {
  id == 1 ? CGSize(width: 0, height: 8) : .zero
}
#if SCROLL
  extension Snapshot {
    func role(_ id: UInt32) -> SceneRole? { nil }
  }
#endif
final class Card: SceneControl {
  var visits = 0
  override var isHidden: Bool {
    get {
      visits += 1
      return super.isHidden
    }
    set { super.isHidden = newValue }
  }
}
@main @MainActor struct Shelf {
  static func main() {
    let host = SessionView()
    let page = SceneScroll(frame: CGRect(x: 0, y: 0, width: 300, height: 500))
    let shelf = SceneScroll(frame: CGRect(x: 0, y: 40, width: 300, height: 120))
    page.addSubview(shelf)
    shelf.host = host
    shelf.tag = 1
    shelf.contentSize = CGSize(width: 875, height: 120)
    var r = ExactSceneClipRect()
    (r.width, r.height) = (300, 120)
    host.snapshot!.clips[1] = r
    host.snapshot!.clips[2] = r
    // A child that can take the drag even in the shadow exposes a widened hit region.
    let card = Card(frame: CGRect(x: 0, y: -8, width: 875, height: 136))
    shelf.addSubview(card)
    host.clip(1, shelf)
    for x: CGFloat in [0, 175, 350] {
      shelf.contentOffset.x = x
      guard !shelf.clipsToBounds, shelf.layer.mask?.frame == shelf.bounds.insetBy(dx: 0, dy: -8),
        shelf.frame.height == 120, shelf.contentSize.width == 875 else {
        fputs("wrong paint clip", stderr)
        exit(1)
      }
      guard page.hitTest(CGPoint(x: 60, y: 159), with: nil) === card,
        page.hitTest(CGPoint(x: 60, y: 164), with: nil) === page else {
        fputs("wrong drag owner", stderr)
        exit(2)
      }
      card.visits = 0
      _ = page.hitTest(CGPoint(x: 60, y: 164), with: nil)
      guard card.visits == 0 else {
        fputs("searched the cards for a drag outside the shelf", stderr)
        exit(3)
      }
    }
    var node = ExactSceneNode()
    (node.node, node.width, node.height) = (2, 300, 120)
    host.snapshot!.nodes[2] = node
    shelf.tag = 2
    host.clip(2, shelf)
    precondition(shelf.clipsToBounds && shelf.layer.mask == nil)
    #if SCROLL
      let box = CGRect(x: 0, y: 40, width: 300, height: 120)
      (node.node, r.x, r.y, r.width, r.height) = (1, 2, 2, 296, 116)
      host.snapshot!.nodes[1] = node
      host.snapshot!.clips[1] = r
      var paint = ExactScenePaint()
      (paint.top, paint.right, paint.bottom, paint.left) = (2, 2, 2, 2)
      host.snapshot!.paints[1] = paint
      host.views[1] = shelf
      shelf.tag = 1
      host.style(1)
      shelf.frame = scrollBacking(shelf, box)
      host.clip(1, shelf)
      precondition(shelf.frame == box.insetBy(dx: 2, dy: 2))
      guard page.hitTest(CGPoint(x: 60, y: 41), with: nil) === shelf,
        page.hitTest(CGPoint(x: 60, y: 43), with: nil) === card,
        page.hitTest(CGPoint(x: 60, y: 39), with: nil) === page else {
        fputs("the border lost its pan", stderr)
        exit(4)
      }
    #endif
  }
}
"#,
        ]
        .concat(),
    )
    .unwrap();
    let run = |source: &std::path::Path| {
        compile_swift(&[&style, source, &harness], &bin, true);
        Command::new(&bin).output().unwrap()
    };
    let succeeds = |run: Output| {
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{error}");
    };
    succeeds(run(&paint));
    // Only a scroll whose border the host paints takes touches there.
    let files = [style.as_path(), &paint, &harness];
    compile_scene_with_defines(&files, &bin, true, false, &["SCROLL"]);
    succeeds(Command::new(&bin).output().unwrap());
    let seed = temp.path().join("Widened.swift");
    let source = fs::read_to_string(&paint).unwrap();
    let widened = source.replace("mask.port = port", "mask.port = mask.frame");
    assert_ne!(source, widened);
    fs::write(&seed, widened).unwrap();
    let wrong = run(&seed);
    assert!(
        !wrong.status.success()
            && String::from_utf8_lossy(&wrong.stderr).contains("wrong drag owner")
    );
}

#[test]
fn rounded_clips_follow_scene_revisions() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("CardProbe.swift");
    let bin = temp.path().join("cards");
    let clip = root().join("apple/clip/RoundedClip.swift");
    fs::write(
        &harness,
        [
            BOX_HOST,
            include_str!("../../../text-size/TextSizeCategory.swift"),
            &exact_apple_tool::build::font_leading_swift(true),
            include_str!("RoundedCards.swift"),
            r#"
@main @MainActor struct Cards {
  static func main() {
    checkRevisions()
    checkRoundedCards()
  }
}
"#,
        ]
        .concat(),
    )
    .unwrap();
    let run = |reader: &std::path::Path| {
        compile_scene_with_defines(
            &[
                &root().join("apple/swift/Style.swift"),
                &root().join("apple/swift/RowPreview.swift"),
                reader,
                &harness,
            ],
            &bin,
            true,
            true,
            &["NATIVE_HINTS", "TYPOGRAPHY", "IMAGES"],
        );
        Command::new(&bin).output().unwrap()
    };
    let result = run(&clip);
    assert!(result.status.success(), "{result:?}");
    let path = temp.path().join("FrameOnly.swift");
    let source = fs::read_to_string(clip).unwrap();
    let seeded = source.replacen(
        "scene.row(id, .boxshadow) as ExactSceneBoxShadow? != nil",
        "false",
        1,
    );
    assert_ne!(source, seeded);
    fs::write(&path, seeded).unwrap();
    let result = run(&path);
    assert_eq!(result.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&result.stderr).contains("wrong rounded clip at shadow"));
}
