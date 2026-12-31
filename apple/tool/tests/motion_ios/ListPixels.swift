#if os(iOS)
  import UIKit
#else
  import AppKit
  extension ExactSceneTransform { var planarAngle: CGFloat { 0 } }
#endif

#if os(macOS)
  private final class FlippedCard: NSView {
    override var isFlipped: Bool { true }
  }

  @MainActor private func checkProjectedHits() {
    _ = NSApplication.shared
    let window = NSWindow(
      contentRect: CGRect(x: 0, y: 0, width: 640, height: 360), styleMask: .borderless,
      backing: .buffered, defer: false)
    window.alphaValue = 0
    let page = FlippedCard(frame: window.contentView!.bounds)
    window.contentView = page
    page.wantsLayer = true
    let card = FlippedCard(frame: CGRect(x: 160, y: 100, width: 320, height: 160))
    card.wantsLayer = true
    page.addSubview(card)
    let button = NSButton(frame: CGRect(x: 8, y: 10, width: 64, height: 32))
    card.addSubview(button)
    window.orderFront(nil)
    defer { window.orderOut(nil) }
    window.displayIfNeeded()
    let layer = card.layer!
    var row = ExactSceneTransform()
    row.has_list = 2
    row.scale = 1
    row.scale_y = 1
    func show(_ degrees: Float, _ distance: Float, _ shift: Float = 0) {
      row.matrix = (degrees, 1 / distance, 0, 0, 0, 0)
      row.tx = shift
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      precondition(placeList(card, row, card.bounds.size))
      CATransaction.commit()
      CATransaction.flush()
    }
    for sign: CGFloat in [1, -1] {
      show(Float(sign) * 6, 800, Float(sign) * 80)
      func projected(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
        layer.convert(CGPoint(x: x, y: y), to: page.layer)
      }
      func height(_ x: CGFloat) -> CGFloat {
        projected(x, 160).y - projected(x, 0).y
      }
      precondition(abs(height(0) - 160 / (1 - sign * 0.2 * sin(.pi / 30))) < 0.01)
      precondition(abs(height(320) - 160 / (1 + sign * 0.2 * sin(.pi / 30))) < 0.01)
      let screen = page.convert(projected(9, 12), to: nil)
      let hit = listWindowPoint(button, screen)!
      precondition(abs(hit.x - 1) < 0.01 && abs(hit.y - 2) < 0.01, "button point \(hit)")
    }
    show(90, .infinity)
    precondition(listHit(card, .zero) == nil)
    show(90, 800)
    precondition(listHit(card, CGPoint(x: 160, y: 80)) == nil)
    precondition(listHit(card, CGPoint(x: 100, y: 80)) == nil)
    show(-45, 50)
    precondition(listHit(card, CGPoint(x: 60, y: 80)) == nil)
    clearMacList(layer)
    precondition(listHit(card, .zero) == .zero)
  }
#endif

@MainActor func checkListPixels() {
  #if os(macOS)
    checkProjectedHits()
  #endif
  #if os(iOS)
    let parent = UIView(frame: CGRect(x: 0, y: 0, width: 250, height: 130))
    let box = UIView(frame: CGRect(x: 20, y: 20, width: 200, height: 80))
    parent.addSubview(box)
    let root = parent.layer
    let layer = box.layer
    @MainActor func hit(_ p: CGPoint) -> Bool {
      boxPoint(box, p, parent).map { box.bounds.contains($0) } ?? false
    }
  #else
    let parent = NSView(frame: CGRect(x: 0, y: 0, width: 250, height: 130))
    let box = NSView(frame: CGRect(x: 20, y: 20, width: 200, height: 80))
    parent.layer = CALayer()
    parent.wantsLayer = true
    box.layer = CALayer()
    box.wantsLayer = true
    parent.addSubview(box)
    let root = parent.layer!
    let layer = box.layer!
    root.bounds = parent.bounds
    layer.bounds = box.bounds
    if layer.superlayer == nil { root.addSublayer(layer) }
    layer.anchorPoint = .zero
    layer.position = box.frame.origin
    @MainActor func hit(_ p: CGPoint) -> Bool {
      listHit(box, box.convert(p, from: parent)).map { box.bounds.contains($0) } ?? false
    }
  #endif
  CATransaction.begin()
  CATransaction.setDisableActions(true)
  layer.backgroundColor = CGColor(gray: 1, alpha: 1)
  var row = ExactSceneTransform()
  row.has_list = 1
  row.scale = 1
  row.scale_y = 1
  row.pivot_y = -40
  for (degrees, scale, shift) in [(-3.0, 1.06, -4.444), (-0.5, 1.03, -0.719), (0, 0, 0)] {
    row.matrix = (1, 0, Float(tan(degrees * .pi / 180) * scale), Float(scale), 0, 0)
    #if os(iOS)
      layer.transform = boxListMatrix(row, CATransform3DIdentity)
    #else
      precondition(placeList(box, row, box.bounds.size))
    #endif
    if degrees == -0.5 {
      // The held clock is 17.5% through the animation, halfway to its 35% stop.
      let sample = MotionList(
        samples: [
          [0, 1, 0, -0.05555224, 1.06, 0, 0],
          [0.175, 1, 0, -0.008988674, 1.03, 0, 0], [0.35, 1, 0, 0.03492077, 1, 0, 0],
        ], progress: 0.175)
      let centre = CGPoint(
        x: (0.5 - layer.anchorPoint.x) * 200, y: (0.5 - layer.anchorPoint.y) * 80)
      layer.transform = MotionList(row, centre: centre).applying(
        to: CATransform3DIdentity, replacing: sample)
    }
    if scale == 0 {
      precondition(!hit(CGPoint(x: 100, y: 20)))
      continue
    }
    let image = CGContext(
      data: nil, width: 1000, height: 520, bitsPerComponent: 8,
      bytesPerRow: 1000, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)!
    image.scaleBy(x: 4, y: 4)
    root.render(in: image)
    let pixels = image.data!.assumingMemoryBound(to: UInt8.self)
    let y = 20 + 79 * scale
    let line = (519 - Int(y * 4)) * 1000
    let xs = (0..<1000).filter { pixels[line + $0] > 127 }
    precondition(!xs.isEmpty)
    precondition(abs(Double(xs.first!) / 4 - (20 + shift)) < 0.4)
    precondition(abs(Double(xs.last! + 1) / 4 - (220 + shift)) < 0.4)
    precondition(hit(CGPoint(x: 20 + shift / 2, y: y)))
    precondition(!hit(CGPoint(x: 220 + shift / 2, y: y)))
  }
  CATransaction.commit()
}

#if os(iOS)
  @MainActor func checkListMotion(_ session: SessionView, _ host: MotionHost) {
    let scroll = UIScrollView(frame: CGRect(x: 10, y: 10, width: 200, height: 120))
    let child = UIView(frame: CGRect(x: 30, y: 170, width: 100, height: 40))
    scroll.contentSize = CGSize(width: 200, height: 400)
    scroll.contentOffset.y = 150
    scroll.addSubview(child)
    session.addSubview(scroll)
    defer { scroll.removeFromSuperview() }
    let p = CGPoint(x: 40, y: 180)
    func checkHit() {
      let point = boxPoint(child, p, scroll)
      check(
        point == child.convert(p, from: scroll) && point == CGPoint(x: 10, y: 10), "scrolled child")
    }
    checkHit()
    let slide = CABasicAnimation(keyPath: "position.x")
    slide.fromValue = 10
    slide.toValue = 30
    slide.duration = 10
    scroll.layer.add(slide, forKey: "slide")
    CATransaction.flush()
    checkHit()
    let stops = [Float(0), 1].map {
      MotionStopSpec(
        offset: $0, easing: nil, opacity: nil, translate: nil, scale: nil, rotate: nil,
        background: nil)
    }
    let spec = MotionAnimSpec(
      name: "awning", durationMs: 0, delayMs: 500, iterations: 1, infinite: false, paused: false,
      direction: 0, fillMode: 3, easing: .linear,
      transforms: [[0, 1, 0, -0.05555224, 1.06, 0, 0], [1, 1, 0, 0, 1, 0, 0]], transformStops: 3,
      stops: stops)
    let basis = KeyframeBasis(size: child.bounds.size, alpha: 1, transform: MotionRestTransform())
    _ = host.attachSingleKeyframeSpec(
      spec, index: 0, initialLocalTime: 0, nodeId: 401, runToken: 0, layers: [child.layer],
      bgLayer: child.layer, basis: basis, restingBg: nil, isDark: false, isExit: false)
    let hold = child.layer.animation(forKey: "exact.keyframe.0.transform") as? CAKeyframeAnimation
    let first = (hold?.values?.first as? NSValue)?.caTransform3DValue
    check(
      hold?.duration == 0.5 && abs((first?.m21 ?? 0) + 0.05555224) < 1e-6,
      "hold the initial shear during the delay")

    // A ten-second linear run from the resting shear to identity, encoded by the scene writer.
    let wire =
      "RVhLQQEBAAYAYXduaW5nAEAcRgAAAAAAAIA/AAMEAAEAAAACAAAAAAAAgD8AAAAAv4pjvRSuhz8AAAAAAAAAAAAAgD8AAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAABAACAPwAA"
    let id: UInt32 = 402
    let view = UIView(frame: child.frame)
    let scene = session.snapshot!
    session.views[id] = view
    scene.nodes[id] = ExactSceneNode(node: id, generation: 1, width: 100, height: 40)
    scene.keyframeAnims[id] = ExactSceneKeyframeAnim(node: id, flags: 1)
    scene.keyframeWires[id] = Array(wire.utf8)
    var row = ExactSceneTransform()
    row.node = id
    row.has_list = 1
    row.matrix = (1, 0, -0.05555224, 1.06, 0, 0)
    scene.transforms[id] = row
    session.syncMotionApply([id])
    func startScale() -> CGFloat {
      let track = view.layer.animation(forKey: "exact.keyframe.0.transform") as? CAKeyframeAnimation
      return (track?.values?.first as? NSValue)?.caTransform3DValue.m22 ?? 0
    }
    check(abs(startScale() - 1.06) < 1e-6, "implicit transform at rest")
    row.scale_y = 0.5
    scene.transforms[id] = row
    session.reapplyMotionTransforms(MockRevision(transforms: [row]))
    check(abs(startScale() - 0.53) < 1e-6, "changed scale under a running list")
    let animation = view.layer.animation(forKey: "exact.keyframe.0.transform")!
    animation.delegate!.animationDidStop!(animation, finished: true)
    check(view.layer.transform.m21 == 0, "forwards fill holds the last stop")
    row.matrix = (1, 0, 0.25, 1, 0, 0)
    scene.transforms[id] = row
    session.reapplyMotionTransforms(MockRevision(transforms: [row]))
    check(
      abs(view.layer.transform.m21 - 0.25) < 1e-6,
      "a new resting list supersedes the completed fill, got \(view.layer.transform.m21)")
    session.retireMotion(id)
    session.views[id] = nil
  }

  @MainActor func checkListTransition(
    _ session: SessionView, _ scene: Snapshot, _ cases: [(String, String, [CGFloat])]
  ) {
    let id: UInt32 = 405
    let box = UIView(frame: CGRect(x: 20, y: 20, width: 100, height: 40))
    session.addSubview(box)
    session.views[id] = box
    let layer = box.layer
    layer.speed = 0
    layer.timeOffset = 10
    defer {
      session.retireTransform(id)
      session.outerShadows[id] = nil
      scene.transforms[id] = nil
      scene.listWires[id] = nil
      session.views[id] = nil
      box.removeFromSuperview()
    }
    var row = ExactSceneTransform()
    row.node = id
    row.has_list = 1
    row.transitions = 256
    row.pivot_y = -20
    row.rotate_timing.duration = 0.3
    func sync(_ text: String) {
      scene.transforms[id] = row
      scene.listWires[id] = Array(text.utf8)
      session.syncTransform(id)
      CATransaction.flush()
    }
    func update(_ angle: Double, _ scale: Double) {
      row.matrix = (1, 0, Float(tan(angle * .pi / 180) * scale), Float(scale), 0, 0)
      sync(angle == 0 ? "none" : "skewX(\(angle)deg) scale(1, \(scale))")
    }
    func corner(_ elapsed: Double, _ angle: CGFloat, _ scale: CGFloat) {
      layer.timeOffset += elapsed
      CATransaction.flush()
      let live = layer.presentation() ?? layer
      let p = live.convert(CGPoint(x: 0, y: 40), to: live.superlayer)
      let reach = 20 - CGFloat(row.pivot_y)
      let expected = CGPoint(
        x: 20 + tan(angle * .pi / 180) * scale * reach, y: 60 + (scale - 1) * reach)
      check(hypot(p.x - expected.x, p.y - expected.y) < 0.02, "corner \(p), expected \(expected)")
    }
    update(0, 1)
    update(60, 2)
    corner(0.15, 30, 1.5)
    let inside = boxPoint(box, CGPoint(x: 142, y: 73), session)!
    let outside = boxPoint(box, CGPoint(x: 30, y: 73), session)!
    check(box.bounds.contains(inside) && !box.bounds.contains(outside), "hit the moving shear")
    row.pivot_y = 0
    update(60, 2)
    corner(0, 30, 1.5)
    row.pivot_y = -20
    update(0, 1)
    corner(0, 30, 1.5)
    corner(0.075, 15, 1.25)
    update(-15, 1.75)
    corner(0, 15, 1.25)
    corner(0.15, 0, 1.5)
    row.rotate_timing.curve = .max
    update(0, 1)
    corner(0, 0, 1)
    row.rotate_timing.curve = 5
    update(60, 2)
    corner(0.15, 36.6296, 1.61049)
    transitionList(layer, row, scene, CATransform3DIdentity, .zero, nil, false, true, []) { _ in }
    corner(0, 60, 2)
    row.pivot_y = 0
    for (from, to, expected) in cases {
      row.rotate_timing.curve = .max
      sync(from)
      row.rotate_timing.curve = 0
      sync(to)
      layer.timeOffset += 0.15
      CATransaction.flush()
      let m = layer.presentation()!.affineTransform()
      let actual = [m.a, m.b, m.c, m.d, m.tx, m.ty]
      check(
        zip(actual, expected).allSatisfy { abs($0 - $1) < 0.0001 },
        "\(from) to \(to) gave \(actual), expected \(expected)")
    }
    session.still = true
    update(0, 1)
    session.still = false
    corner(0, 0, 1)
    let shadow = CALayer()
    session.outerShadows[id] = [shadow]
    beginMotionResults(session)
    update(60, 2)
    var answers = [Bool]()
    MotionResults.of(session).follow(id) { _, finished in
      answers.append(finished)
      return true
    }
    corner(0.15, 30, 1.5)
    beginMotionResults(session)
    row.pivot_y = -20
    update(60, 2)
    corner(0, 30, 1.5)
    let joining = CALayer()
    session.outerShadows[id] = [shadow, joining]
    update(60, 2)
    shadow.removeAllAnimations()
    joining.removeAllAnimations()
    layer.beginTime = CACurrentMediaTime()
    layer.speed = 1
    CATransaction.flush()
    let deadline = Date().addingTimeInterval(5)
    while answers.isEmpty && Date() < deadline {
      RunLoop.main.run(mode: .default, before: deadline)
    }
    check(answers == [true], "resized transition should finish once, got \(answers)")
  }
#endif
