import UIKit

enum SceneScopeAccent: UInt32 { case inherit, auto, rgba }
enum SceneScopeScheme: UInt32 { case inherit, light, dark }
struct ExactSceneColourScope {
  var scheme: UInt32 = 0
  var accent = SceneScopeAccent.rgba.rawValue
  var light: UInt32 = 0x1234_56ff
  var dark: UInt32 = 0xabcd_efff
}
enum Table { case colourscope }
struct Snapshot {
  var outer = ExactSceneColourScope()
  var inner: ExactSceneColourScope?
  func row(_ id: UInt32, _ table: Table) -> ExactSceneColourScope? { id == 2 ? outer : inner }
  func parent(_ id: UInt32) -> Int { id == 1 ? 2 : -1 }
}

@MainActor final class SessionView {
  var snapshot: Snapshot? = Snapshot()
  // Palette
}

final class SurfaceView: UIView {
  let host = SessionView()
  var style = UIUserInterfaceStyle.light
  var contrast = UIAccessibilityContrast.normal
  override var traitCollection: UITraitCollection {
    UITraitCollection(traitsFrom: [
      UITraitCollection(userInterfaceStyle: style),
      UITraitCollection(accessibilityContrast: contrast),
    ])
  }
  func named(_ name: String) -> UInt64 {
    Array(name.utf8).withUnsafeBufferPointer {
      host.surfaceColour(self, 1, .max - 1, $0.baseAddress, $0.count)
    }
  }
  var ink: UInt64 = 0
  var tint: UInt64 = 0
  var teal: UInt64 = 0
  func turned() {
    ink = host.surfaceColour(self, 1, 3)
    tint = named("tintColor")
    teal = named("systemTealColor")
  }
}

// Appearance

Task { @MainActor in
  func drain() async {
    await withCheckedContinuation { done in
      DispatchQueue.main.async { done.resume() }
    }
  }
  let window = UIWindow(frame: .zero)
  window.tintColor = UIColor { $0.userInterfaceStyle == .dark ? .magenta : .orange }
  let view = SurfaceView()
  window.addSubview(view)
  for style in [UIUserInterfaceStyle.light, .dark] {
    view.style = style
    for contrast in [UIAccessibilityContrast.normal, .high] {
      view.contrast = contrast
      for (name, native) in [
        ("systemTealColor", UIColor.systemTeal), ("secondaryLabelColor", .secondaryLabel),
      ] {
        let colour = native.resolvedColor(with: view.traitCollection)
        var r: CGFloat = 0
        var g: CGFloat = 0
        var b: CGFloat = 0
        var a: CGFloat = 0
        precondition(colour.getRed(&r, green: &g, blue: &b, alpha: &a))
        let actual = view.named(name)
        for (shift, channel) in zip([24, 16, 8, 0], [r, g, b, a]) {
          let byte = Int((min(1, max(0, channel)) * 255).rounded())
          precondition(abs(Int((actual >> shift) & 255) - byte) <= 1, name)
        }
      }
    }
  }
  precondition(view.named("named:Cover") == 0xfad9_8cff)
  precondition(view.named("named:Missing") == .max)
  precondition(view.named("unlistedColor") == .max)
  view.style = .light
  view.contrast = .normal
  view.tintColor = .red
  view.turned()
  precondition(view.ink == 0x1234_56ff && view.tint == view.ink)
  view.host.snapshot?.outer.light = 0x9876_54ff
  view.turned()
  precondition(view.ink == 0x9876_54ff && view.tint == view.ink)
  precondition(view.host.surfaceColour(view, 1, 5) == 0x9876_5433)
  // The first binding precedes UIKit installing the scope on the view.
  view.host.snapshot?.inner = ExactSceneColourScope(
    scheme: SceneScopeScheme.dark.rawValue, accent: SceneScopeAccent.inherit.rawValue)
  precondition(view.named("tintColor") == 0xabcd_efff)
  view.host.snapshot?.inner?.accent = SceneScopeAccent.auto.rawValue
  precondition(view.host.surfaceColour(view, 1, .max) == .max)
  precondition(view.named("tintColor") == 0xff00_ffff)
  precondition(view.host.surfaceColour(view, 1, 7) == 0xff00_ffff)
  view.host.snapshot?.outer.accent = SceneScopeAccent.inherit.rawValue
  view.host.snapshot?.inner?.accent = SceneScopeAccent.inherit.rawValue
  view.tintColor = UIColor { $0.userInterfaceStyle == .dark ? .green : .red }
  precondition(view.named("tintColor") == 0x00ff_00ff)
  view.host.snapshot = nil
  precondition(view.named("tintColor") == 0xff00_00ff)
  view.tintColor = .green
  view.turned()
  precondition(view.tint == 0x00ff_00ff)
  await drain()
  view.tintColor = .blue
  view.tintColorDidChange()
  await drain()
  let tint = view.tint

  let normal = view.teal
  let previous = view.traitCollection
  view.contrast = .high
  view.traitCollectionDidChange(previous)
  await drain()
  let high = view.named("systemTealColor")
  precondition(high != normal)
  let contrast = view.teal

  view.host.snapshot = Snapshot()
  view.turned()
  let light = view.traitCollection
  view.style = .dark
  view.traitCollectionDidChange(light)
  await drain()
  let changed = view.ink == 0xabcd_efff
  precondition(tint == (changed ? 0x0000_ffff : 0x00ff_00ff))
  precondition(contrast == (changed ? high : normal))
  print(view.ink)
  exit(0)
}
dispatchMain()
