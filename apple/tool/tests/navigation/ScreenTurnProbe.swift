import UIKit

typealias GeometryScene = SceneDelegate

private final class TurnGeometry: UIWindowScene.Geometry {
  var position = UIInterfaceOrientation.unknown
  override var interfaceOrientation: UIInterfaceOrientation { position }
}

private final class TurnScene: UIWindowScene {
  var reading: TurnGeometry!
  override var effectiveGeometry: UIWindowScene.Geometry { reading }
}

private final class TurnWindow: UIWindow {
  var shown: TurnScene?
  override var windowScene: UIWindowScene? {
    get { shown }
    set { shown = newValue as? TurnScene }
  }
}

@MainActor func resampleScreen(_ view: SessionView) {
  view.scheduleViewportUpdate()
}

@main
@MainActor
struct ScreenTurnProbe {
  static func main() {
    // Safari on iOS 26.5. The phone refuses upside down, so only the pad has a reading there.
    let rows: [(UIInterfaceOrientation, String, Int?, Int)] = [
      (.portrait, "portrait-primary", 0, 90),
      (.landscapeRight, "landscape-primary", 90, 0),
      (.portraitUpsideDown, "portrait-secondary", nil, 270),
      (.landscapeLeft, "landscape-secondary", 270, 180),
    ]
    let types = [
      "portrait-primary", "portrait-secondary", "landscape-primary", "landscape-secondary",
    ]
    for (position, type, phone, tablet) in rows {
      for pad in [false, true] {
        let bits = Int(screenBits(position, pad: pad) >> 21)
        precondition(types[bits & 3] == type)
        precondition((bits >> 2) * 90 == (pad ? tablet : phone ?? 180))
      }
    }
    // UIKit creates scenes and geometry only in an app. Supply those two readings at the boundary.
    let scene = class_createInstance(TurnScene.self, 0) as! TurnScene
    scene.reading = class_createInstance(TurnGeometry.self, 0) as? TurnGeometry
    let delegate = SceneDelegate()
    let window = TurnWindow(frame: CGRect(x: 0, y: 0, width: 844, height: 390))
    let screen = ScreenController()
    let view = SessionView(frame: window.bounds)
    screen.sessions = [view]
    delegate.window = window
    window.rootViewController = screen
    window.addSubview(view)
    window.shown = scene
    let pad = UIDevice.current.userInterfaceIdiom == .pad
    func matches(_ sample: ExactViewportSample, _ position: UIInterfaceOrientation) -> Bool {
      var expected = screenBits(position, pad: pad)
      if #available(iOS 26, *) { expected |= 1 << 28 }
      return sample.preferences & ((15 << 21) | (1 << 28)) == expected
    }
    scene.reading.position = .landscapeLeft
    probe_contain()
    precondition(view.samplesBeforeOpen, "orientation reader opened before the sample")
    if let error = view.prepareOpeningViewport() { preconditionFailure(error) }
    let first = probe_last_sample()
    precondition(matches(first, .landscapeLeft), "missing opening landscape")
    let callbacks: UIWindowSceneDelegate = delegate
    func checkTurn() {
      precondition(view.viewportUpdatePending, "geometry change did not schedule a sample")
      view.publishPendingViewport()
      let sample = probe_last_sample()
      precondition(sample.width == first.width && sample.height == first.height)
      precondition(matches(sample, .landscapeRight), "missed the half turn")
      precondition(probe_sample_calls() == 2, "unexpected viewport commit")
    }
    let prior = scene.reading!
    scene.reading = class_createInstance(TurnGeometry.self, 0) as? TurnGeometry
    scene.reading.position = .landscapeRight
    if #available(iOS 26.0, *) {
      callbacks.windowScene?(scene, didUpdateEffectiveGeometry: prior)
      checkTurn()
    }
    callbacks.windowScene?(
      scene, didUpdate: window, interfaceOrientation: .landscapeLeft,
      traitCollection: view.traitCollection)
    checkTurn()
    print("Screen turns passed")
  }
}
