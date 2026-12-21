extension SessionView {
  func clip(_ id: UInt32, _ view: UIView) {}
}
private func notifyScrollRebalanceImages(_ host: SessionView) {}

private final class ResizingStrip: MountedScroll {
  enum Motion: CaseIterable { case idle, returnedToStart, moved, tracking, dragging, decelerating }
  var requestedX: [CGFloat] = []
  var originWrites: Int { requestedX.count }
  override var contentOffset: CGPoint {
    willSet { requestedX.append(newValue.x) }
  }

  func checkReturnToClamp(_ pixel: CGFloat, resize: (CGFloat, CGFloat, CGFloat) -> Void) {
    func roundTrip(_ action: () -> Void) -> CGFloat {
      resize(374, 565, 673)
      contentOffset.y = 69
      resize(280, 564, 597)
      action()
      motion = .idle
      resize(374, 565, 673)
      return contentOffset.y
    }
    let sideways = roundTrip {
      motion = .dragging
      contentOffset.x = pixel
      contentOffset.x = 0
    }
    FoldHostProbeMain.check(sideways == 69, "horizontal motion replaced the saved row")
    let bounce = roundTrip {
      motion = .dragging
      contentOffset.y += pixel
      contentOffset.y = 33
    }
    FoldHostProbeMain.check(bounce == 69, "edge bounce replaced the saved row")
    let other = roundTrip {
      let detached = ResizingStrip(frame: frame)
      detached.tag = tag
      detached.host = host
      detached.contentSize = contentSize
      detached.motion = .dragging
      detached.contentOffset.y = 14
    }
    FoldHostProbeMain.check(other == 69, "a detached list replaced the saved row")
    for state in [Motion.idle, .tracking, .dragging, .decelerating] {
      let actual = roundTrip {
        motion = state
        contentOffset.y -= pixel
        contentOffset.y = 33
      }
      let expected: CGFloat = state == .dragging || state == .decelerating ? 33 : 69
      FoldHostProbeMain.check(
        actual == expected, "returned to clamp during \(state), got \(actual)")
    }
  }

  var motion = Motion.idle
  override var isTracking: Bool { motion == .tracking || super.isTracking }
  override var isDragging: Bool { motion == .dragging || super.isDragging }
  override var isDecelerating: Bool { motion == .decelerating || super.isDecelerating }
}

extension FoldHostProbeMain {
  static func checkEditorReveal() {
    let port = ViewportScroll(frame: CGRect(x: 0, y: 0, width: 466, height: 374))
    port.contentInsetAdjustmentBehavior = .never
    port.contentInset = UIEdgeInsets(top: 82, left: 0, bottom: 0, right: 84)
    port.contentSize = CGSize(width: 382, height: 800)
    port.contentOffset = CGPoint(x: 0, y: -82)
    let field = CGRect(x: 32, y: 93, width: 402, height: 22)
    port.scrollRectToVisible(field, animated: false)
    check(port.contentOffset.x == 0, "a stale field width shifted a fitting page")
    port.scrollRectToVisible(field.offsetBy(dx: -52, dy: 400), animated: false)
    check(port.contentOffset.x == 0 && port.contentOffset.y > 0, "vertical reveal lost its axis")
    port.contentSize.width = 700
    port.scrollRectToVisible(field, animated: false)
    check(port.contentOffset.x > 0, "a wide document lost horizontal reveal")
  }

  static func appendedCards() {
    for growth: CGFloat in [0, 80] {
      for (left, right): (CGFloat, CGFloat) in [(0, 84), (42, 42), (84, 0)] {
        let strip = UIScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 140))
        let host = insetHost(strip, size: CGSize(width: 920, height: 140))
        let native = UIScrollView(frame: host.bounds)
        host.addSubview(native)
        native.contentSize = strip.contentSize
        strip.contentOffset.x = 600
        native.contentOffset = strip.contentOffset
        let saved = ViewportScrollInsets.Position(strip)
        native.contentSize.width += growth
        strip.contentSize.width += left + right + growth
        host.terms.overlap.left = Float(left)
        host.terms.overlap.right = Float(right)
        host.padding = host.terms.overlap
        host.applyReportedInsets([11: saved])
        let expected = native.contentOffset.x + left + (growth == 0 ? right : 0)
        check(
          strip.contentOffset.x == expected,
          "clearance followed appended cards: expected \(expected), got \(strip.contentOffset.x)")
        check(strip.contentInset == .zero, "the cards duplicated the safe area")
        check(strip.horizontalScrollIndicatorInsets.right == right, "last card hid the indicator")
        host.applyReportedInsets()
        check(strip.contentOffset.x == expected, "the repeated sample moved the strip")
      }
    }
  }

  // The phone can show every card in landscape without any side inset.
  static func compactStrip() {
    checkEditorReveal()
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 375, height: 667))
    host.snapshot?.header.revision = 9
    let parent = UIScrollView(frame: host.bounds)
    let strip = ResizingStrip(frame: CGRect(x: 0, y: 0, width: 375, height: 140))
    host.addSubview(parent)
    parent.addSubview(strip)
    strip.contentSize = CGSize(width: 658, height: 140)
    host.views[12] = parent
    host.views[11] = strip
    host.locateScrollInset(12, under: host)
    host.locateScrollInset(11, under: parent)
    host.applyReportedInsets()
    func resize(_ width: CGFloat, _ expected: CGFloat) {
      strip.frame = strip.stripFrame(CGRect(x: 0, y: 0, width: width, height: 140))
      host.applyReportedInsets()
      let x = strip.contentOffset.x
      check(x == expected, "compact gallery at width \(width) expected \(expected), got \(x)")
      let writes = strip.originWrites
      host.applyReportedInsets()
      check(strip.originWrites == writes, "idle compact gallery moved")
    }
    for start in [CGFloat(0), 54, 283] {
      strip.contentOffset.x = start
      resize(667, 0)
      resize(648, min(10, start))
      resize(375, start)
    }
    // Without overflow the scene measures the last card without trailing padding.
    for width in [CGFloat(658), 700] {
      strip.contentOffset.x = 54
      strip.frame = strip.stripFrame(CGRect(x: 0, y: 0, width: 667, height: 140))
      strip.contentSize.width = 644
      host.applyReportedInsets()
      host.applyReportedInsets()
      strip.contentSize.width = width
      resize(375, width == 658 ? 54 : 0)
    }
    strip.contentSize.width = 658
    strip.contentOffset.x = 54
    resize(648, 10)
    strip.contentOffset.x = 4
    resize(667, 0)
    resize(375, 4)
    strip.contentOffset.x = 283
    resize(350, 308)
    resize(375, 283)

    // One display pixel is enough to leave the end or replace a clamped offset.
    let pixel = 1 / strip.traitCollection.displayScale
    let inside = 283 - pixel
    strip.contentOffset.x = inside
    resize(667, 0)
    resize(350, inside)
    resize(375, inside)
    for report in [false, true] {
      strip.contentOffset.x = 54
      resize(648, 10)
      strip.contentOffset.x = 10 - pixel
      if report { host.applyReportedInsets() }
      resize(667, 0)
      resize(375, 10 - pixel)
    }
  }
}
