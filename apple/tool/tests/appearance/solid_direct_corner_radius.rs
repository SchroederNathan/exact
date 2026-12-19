#![cfg(target_os = "macos")]

//! Box paint and style changes in the production UIKit reader.
//!
//! The pattern probe checks retained layers offscreen on Mac Catalyst.
//! The simulator probe compiles the production `apple/swift/Style.swift` for `iphonesimulator` and verifies that a
//! borderless `SceneBox` with uniform `border-radius` and no `ClipRect` retains its layer
//! `cornerRadius` and clears it when paint is removed or replaced by a bordered painted layer,
//! paired with a W1 negative-control seed.

use exact_apple_tool::{
    root,
    simulator::{simctl, Simulator},
};
use std::fs;
use std::path::Path;
use std::process::Command;

fn target(catalyst: bool) -> String {
    let swift_arch = if std::env::consts::ARCH == "aarch64" {
        "arm64"
    } else {
        "x86_64"
    };
    if catalyst {
        format!("{swift_arch}-apple-ios17.0-macabi")
    } else {
        format!("{swift_arch}-apple-ios16.0-simulator")
    }
}

fn compile_swift(files: &[&Path], out: &Path, catalyst: bool) {
    let platform = if catalyst {
        "macosx"
    } else {
        "iphonesimulator"
    };
    let sdk = String::from_utf8(
        Command::new("xcrun")
            .args(["--sdk", platform, "--show-sdk-path"])
            .output()
            .expect("xcrun --show-sdk-path")
            .stdout,
    )
    .unwrap();
    let target = target(catalyst);
    let header = out.with_extension("h");
    let scene = out.with_extension("swift");
    fs::write(&header, exact_scene::C_HEADER).unwrap();
    fs::write(&scene, exact_scene::SWIFT).unwrap();
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "swiftc",
        "-sdk",
        sdk.trim(),
        "-target",
        &target,
        "-parse-as-library",
        "-o",
        out.to_str().unwrap(),
    ]);
    if catalyst {
        let ios = Path::new(sdk.trim()).join("System/iOSSupport");
        cmd.arg("-Fsystem")
            .arg(ios.join("System/Library/Frameworks"));
        cmd.arg("-L").arg(ios.join("usr/lib"));
    }
    cmd.args(["-DBOX_PAINT", "-import-objc-header"])
        .arg(header)
        .arg(scene)
        .args(files);
    let res = cmd.output().expect("swiftc");
    assert!(
        res.status.success(),
        "swiftc failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );
}

const BOX_HOST: &str = r#"
import Foundation
import UIKit

typealias SceneScrollBase = UIScrollView
typealias SceneControlBase = UIControl
func isSceneScrollSurface(_ view: UIView) -> Bool { view is SceneScroll }
func hasGestureBridge(_ view: UIView) -> Bool { false }

extension SceneBox {
  func refreshScopedPaint(after _: UITraitCollection?) {}
}
final class Snapshot {
  var nodes: [UInt32: ExactSceneNode] = [:]
  var clips: [UInt32: ExactSceneClipRect] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  var pattern: ExactSceneBorderPattern?
  var continuous = Set<UInt32>()
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .cliprect: return clips[id] as? T
    case .paint: return paints[id] as? T
    case .borderpattern: return pattern?.node == id ? pattern as? T : nil
    default: return nil
    }
  }
  func parent(_ id: UInt32) -> Int64 { -1 }
  func children(_ id: UInt32) -> [UInt32] { [] }
}
@MainActor
func wantsContinuousClip(_ host: SessionView, _ id: UInt32) -> Bool {
  host.snapshot?.continuous.contains(id) == true
}
final class SessionView: UIView {
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var paintCache: [ObjectIdentifier: LayerPaint] = [:]
  var inkCache: [UInt64: UIColor] = [:]
  var paintOrderNodes = Set<UInt32>()
  var displaySize: CGSize?
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    snapshot?.node(id).map {
      (self, CGRect(origin: $0.frame.origin, size: displaySize ?? $0.frame.size))
    }
  }
  func takePooledLayer() -> CALayer? { nil }
  func poolRemovedLayer(_ layer: CALayer) { layer.removeFromSuperlayer() }
  func frameLayer(_ layer: CALayer, _ rect: CGRect) { layer.frame = rect }
  func placeLayer(_ layer: CALayer, below: CALayer, in parent: CALayer) {
    parent.insertSublayer(layer, below: below)
  }
}

"#;

const SOLID_DIRECT_HARNESS: &str = r#"
@main
@MainActor
struct SolidDirectCornerMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let s = host.snapshot!

    let box = SceneBox(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    box.host = host
    box.tag = 1
    host.views[1] = box
    host.addSubview(box)
    var node = ExactSceneNode()
    node.node = 1
    node.width = 120
    node.height = 80
    s.nodes[1] = node

    var rounded = ExactScenePaint()
    rounded.background_light = 0x153f6aff
    rounded.background_dark = 0x153f6aff
    rounded.top_left_x = 16; rounded.top_left_y = 16
    rounded.top_right_x = 16; rounded.top_right_y = 16
    rounded.bottom_right_x = 16; rounded.bottom_right_y = 16
    rounded.bottom_left_x = 16; rounded.bottom_left_y = 16
    s.paints[1] = rounded
    host.style(1)

    check(
      box.layer.cornerRadius == 16 && box.layer.cornerCurve == .circular,
      "unclipped solidDirect SceneBox must preserve cornerRadius=16; got \(box.layer.cornerRadius)"
    )

    // Transitioning from solidDirect to a bordered painted CALayer clears view.layer.cornerRadius.
    var bordered = rounded
    bordered.top = 1; bordered.right = 1; bordered.bottom = 1; bordered.left = 1
    bordered.top_light = 0x000000ff; bordered.top_dark = 0x000000ff
    bordered.right_light = 0x000000ff; bordered.right_dark = 0x000000ff
    bordered.bottom_light = 0x000000ff; bordered.bottom_dark = 0x000000ff
    bordered.left_light = 0x000000ff; bordered.left_dark = 0x000000ff
    s.paints[1] = bordered
    host.style(1)
    check(
      box.layer.cornerRadius == 0,
      "bordered painted SceneBox without ClipRect must clear view.layer.cornerRadius; got \(box.layer.cornerRadius)"
    )

    // Restoring solidDirect reapplies cornerRadius=16, and removing paint clears it back to 0.
    s.paints[1] = rounded
    host.style(1)
    check(box.layer.cornerRadius == 16, "restored solidDirect SceneBox must have cornerRadius=16")
    s.paints[1] = nil
    host.style(1)
    check(box.layer.cornerRadius == 0, "removing paint must clear SceneBox cornerRadius")

    // A solid border retains the scene's inner clip and paints only once.
    var clip = ExactSceneClipRect()
    clip.node = 1
    (clip.x, clip.y, clip.width, clip.height) = (1, 1, 118, 78)
    s.clips[1] = clip
    s.paints[1] = bordered
    s.continuous.insert(1)
    host.style(1)
    let mask = box.layer.mask as! CAShapeLayer
    let inner = CGRect(x: 1, y: 1, width: 118, height: 78)
    check(mask.frame == inner && mask.bounds == inner, "continuous padding-edge geometry")
    check(mask.path?.boundingBoxOfPath == inner, "retain the logical hit clip")
    check(mask.fillColor == nil && mask.backgroundColor?.alpha == 1, "native alpha mask")
    check(mask.cornerRadius == 15 && mask.cornerCurve == .continuous && mask.masksToBounds,
          "continuous inset radius")
    check(box.layer.borderWidth == 0 && host.layers[1]?.borderWidth == 1, "single stroke")
    check(host.layers[1]?.cornerCurve == .continuous, "continuous outer paint")
    let hit = CGPoint(x: 20, y: 12)
    check(box.layer.convert(hit, to: mask) == hit, "clip origin must not shift hit points")
    check(mask.path?.contains(CGPoint(x: 1, y: 1)) == false, "rounded hit exclusion")
    host.style(1)
    check(box.layer.mask === mask, "retained clip should reuse its mask")
    s.continuous.remove(1)
    host.clip(1, box)
    let circular = box.layer.mask as! CAShapeLayer
    check(circular.cornerRadius == 0 && circular.backgroundColor == nil, "circular fallback")
    check(circular.bounds.origin == .zero && circular.path?.boundingBoxOfPath == inner,
          "circular fallback restores the mask origin")
    s.continuous.insert(1)
    host.clip(1, box)
    var mixed = bordered
    mixed.top_left_y = 12
    s.paints[1] = mixed
    host.style(1)
    check(box.layer.mask?.backgroundColor == nil, "elliptical radii keep the path mask")
    s.paints[1] = bordered
    host.style(1)
    s.clips[1] = nil
    host.style(1)
    check(box.layer.mask == nil && !box.clipsToBounds, "removing overflow clears native clip")

    // PixelGrid may size a box a fraction wider than the layout ClipRect.
    let edge: Float = 0.333
    var square = ExactScenePaint()
    (square.top, square.right, square.bottom, square.left) = (edge, edge, edge, edge)
    node.width = 147.171875
    node.height = 320
    s.nodes[1] = node
    host.displaySize = CGSize(width: 442.0 / 3.0, height: 320)
    s.paints[1] = square
    (clip.x, clip.y) = (edge, edge)
    (clip.width, clip.height) = (node.width - edge - edge, node.height - edge - edge)
    s.clips[1] = clip
    let control = SceneControl()
    host.clip(1, control)
    let physical = control.layer.mask as! CAShapeLayer
    check(abs(physical.frame.maxX * 3 - 441.001) < 0.0001, "trailing inset follows display size")
    check(physical.path?.boundingBoxOfPath.width == CGFloat(clip.width), "retain hit geometry")
    check(physical.cornerRadius == 0, "square edges stay square")
    clip.width -= 12
    s.clips[1] = clip
    host.clip(1, control)
    check(control.layer.mask?.backgroundColor == nil, "custom crops use their authored path")
    host.displaySize = nil
    node.width = 120
    node.height = 80
    s.nodes[1] = node
    s.clips[1] = nil

    // A dimmed pressable must composite its fill and children together.
    let button = SceneControl(frame: box.frame)
    button.alpha = 0.5
    button.isEnabled = false
    button.tag = 2
    host.views[2] = button
    host.addSubview(button)
    let caption = UILabel(frame: button.bounds)
    caption.text = "Continue"
    caption.textColor = .white
    button.addSubview(caption)
    node.node = 2
    s.nodes[2] = node
    s.paints[2] = rounded
    host.style(2)
    check(host.layers[2] == nil && button.layer.backgroundColor != nil,
          "the fill belongs inside the control's opacity group")
    check(button.layer.cornerRadius == 16 && !button.layer.masksToBounds,
          "solid control keeps its radius without clipping descendants")
    check(button.layer.allowsGroupOpacity && button.alpha == 0.5 && !button.isEnabled &&
          caption.superview === button && caption.alpha == 1,
          "single group opacity with an unchanged disabled control and label")
    s.paints[2] = bordered
    host.style(2)
    check(host.layers[2] != nil && button.layer.backgroundColor == nil &&
          button.layer.cornerRadius == 0, "border fallback clears direct control paint")
    s.paints[2] = rounded
    host.style(2)
    check(host.layers[2] == nil && button.layer.cornerRadius == 16,
          "switching back removes the previous sibling")
    s.paints[2] = nil
    host.style(2)
    check(host.layers[2] == nil && button.layer.backgroundColor == nil &&
          button.layer.cornerRadius == 0, "removing paint clears retained control state")

    print("SOLID_DIRECT_CORNER_RADIUS_PASSED")
    exit(0)
  }
}
"#;

#[test]
fn native_clip_uses_published_size_before_placement() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let style = root().join("apple/swift/Style.swift");
    let bin = temp.path().join("native_clip");
    fs::write(
        &harness,
        [
            BOX_HOST,
            r#"
final class NativeContainer: UIView {}
@MainActor func isNativeViewHook(_ host: SessionView, _ view: UIView) -> Bool {
  view is NativeContainer
}
@main @MainActor struct Probe {
  static func main() {
    let host = SessionView()
    let scene = host.snapshot!
    let view = NativeContainer()
    host.views[1] = view
    host.addSubview(view)
    var node = ExactSceneNode()
    node.node = 1
    var paint = ExactScenePaint()
    paint.top_left_x = 15
    paint.top_left_y = 15
    paint.bottom_right_x = 15
    paint.bottom_right_y = 15
    scene.paints[1] = paint
    var clip = ExactSceneClipRect()
    for width in [200, 90] {
      node.width = Float(width)
      node.height = 80
      scene.nodes[1] = node
      clip.width = node.width
      clip.height = node.height
      scene.clips[1] = clip
      let old = view.bounds
      host.style(1)
      let expected = CGRect(origin: old.origin, size: node.frame.size)
      guard let mask = view.layer.mask as? CAShapeLayer, let path = mask.path,
        mask.frame == expected, view.bounds == old,
        !path.contains(CGPoint(x: 1, y: 1)),
        !path.contains(CGPoint(x: expected.width - 1, y: 79)),
        path.contains(CGPoint(x: 20, y: 20))
      else {
        fputs("native clip missed published bounds", stderr)
        exit(2)
      }
      view.bounds = CGRect(x: 3, y: 4, width: width, height: 80)
    }
    scene.clips[1] = nil
    host.style(1)
    precondition(view.layer.mask == nil)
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
    let seeded = source.replacen(" || isNativeViewHook(self, view)", "", 1);
    assert_ne!(source, seeded);
    let path = temp.path().join("Stale.swift");
    fs::write(&path, seeded).unwrap();
    compile_swift(&[&path, &harness], &bin, true);
    let run = Command::new(&bin).output().unwrap();
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("native clip missed published bounds"));
}

#[test]
fn border_patterns_paint_and_reset_on_a_retained_layer() {
    let temp = tempfile::tempdir().unwrap();
    let harness = temp.path().join("Probe.swift");
    let bin = temp.path().join("border_patterns");
    fs::write(
        &harness,
        [BOX_HOST, include_str!("PatternedBorderProbe.swift")].concat(),
    )
    .unwrap();
    compile_swift(
        &[
            &root().join("apple/swift/Style.swift"),
            &root().join("apple/border/BorderPatterns.swift"),
            &harness,
        ],
        &bin,
        true,
    );
    let run = Command::new(bin).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
#[ignore = "runs the production and seeded styles on a dedicated iOS simulator"]
fn solid_direct_borderless_scene_box_preserves_corner_radius_with_w1_seed() {
    let style_src = fs::read_to_string(root().join("apple/swift/Style.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let style_path = tmp.path().join("Style.swift");
    let harness_path = tmp.path().join("Harness.swift");
    let bin = tmp.path().join("solid_direct_corner_radius");

    fs::write(&style_path, &style_src).unwrap();
    fs::write(&harness_path, [BOX_HOST, SOLID_DIRECT_HARNESS].concat()).unwrap();
    compile_swift(&[&style_path, &harness_path], &bin, false);

    let seeded_style = style_src.replacen(
        "clipBoxCorners(id, nil, fallbackRadius: r)",
        "clipBoxCorners(id, nil)",
        1,
    );
    assert_ne!(
        seeded_style, style_src,
        "W1 solidDirect cornerRadius anchor must exist"
    );
    let seeded_path = tmp.path().join("StyleSeed.swift");
    let seeded_bin = tmp.path().join("solid_direct_corner_radius_seed");
    fs::write(&seeded_path, &seeded_style).unwrap();
    compile_swift(&[&seeded_path, &harness_path], &seeded_bin, false);

    let sim = Simulator::fresh_named("solid-direct-radius").expect("owned simulator");
    let run = |path: &Path| simctl(&["spawn", &sim.id, path.to_str().unwrap()]);
    let stdout = run(&bin).expect("a solid box keeps its rounded corners");
    assert!(
        stdout.contains("SOLID_DIRECT_CORNER_RADIUS_PASSED"),
        "missing pass marker in {stdout}"
    );
    let failure = run(&seeded_bin)
        .expect_err("the previous style must clear the radius")
        .to_string();
    assert!(
        failure.contains("exit status: 2")
            && failure.contains("unclipped solidDirect SceneBox must preserve cornerRadius=16"),
        "unexpected failure in the seeded style: {failure}"
    );
}
