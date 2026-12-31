extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { id(name).flatMap { host.snapshot?.text($0) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fatalError("\(label), x \(String(describing: text("x")))") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
      window.displayIfNeeded()
      CATransaction.flush()
    }
    window.alphaValue = 0
    window.orderFront(nil)
    defer { window.orderOut(nil) }
    until("card") { text("x") == "0" }
    window.becomeKey()
    let card = host.views[id("card")!]!
    let button = host.views[id("button")!]!
    let layer = card.layer!
    let page = window.contentView!
    func send(_ type: NSEvent.EventType, _ point: CGPoint) {
      window.sendEvent(
        NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 0.5)!)
    }
    func drag(_ x: Int) {
      send(.leftMouseDragged, card.convert(CGPoint(x: 160 + x, y: 100), to: nil))
      until("drag") { text("x") == String(x) }
    }
    @discardableResult func check(_ sign: CGFloat) -> CGPoint {
      func height(_ x: CGFloat) -> CGFloat {
        layer.convert(CGRect(x: x, y: 0, width: 10, height: 160), to: page.layer).height
      }
      let left = height(0)
      let right = height(310)
      let near: CGFloat = sign == 0 ? 160 : 163.46
      let far: CGFloat = sign == 0 ? 160 : 156.97
      precondition(abs(left - (sign < 0 ? far : near)) < 0.3, "left \(left)")
      precondition(abs(right - (sign < 0 ? near : far)) < 0.3, "right \(right)")
      let p = button.layer!.convert(CGPoint(x: 1, y: 10), to: page.layer)
      let point = page.convert(p, to: nil)
      precondition(host.contentHit(at: point) === button)
      precondition(button.accessibilityFrame().contains(window.convertPoint(toScreen: point)))
      return point
    }
    let start = card.convert(CGPoint(x: 160, y: 100), to: nil)
    send(.leftMouseDown, start)
    drag(80)
    check(1)
    drag(-80)
    check(-1)
    send(.leftMouseUp, CGPoint(x: start.x - 80, y: start.y))
    until("release") { text("x") == "0" }
    check(0)
    send(.leftMouseDown, start)
    drag(80)
    window.resignKey()
    until("cancel") { text("x") == "0" }
    check(0)
    window.becomeKey()
    for (name, x, taps) in [("right", 80, "1"), ("left", -80, "2")] {
      host.views[id(name)!]!.accessibilityPerformPress()
      until(name) { text("x") == String(x) }
      precondition(window.makeFirstResponder(button))
      let point = check(CGFloat(x) / 80)
      let mask = button.layer!.convert(button.focusRingMaskBounds, to: page.layer)
      let frame = window.convertToScreen(page.convert(mask, to: nil))
      precondition(frame == button.accessibilityFrame())
      func checkFrame(_ view: NSView, _ rect: CGRect, _ actual: CGRect) {
        let projected = view.layer!.convert(rect, to: page.layer)
        let expected = window.convertToScreen(page.convert(projected, to: nil))
        precondition(actual == expected, "accessibility frame \(actual), expected \(expected)")
      }
      let toggle = (host.views[id("read")!]! as! MacFormView).control
      checkFrame(toggle, toggle.bounds, toggle.cell!.accessibilityFrame())
      let field = host.views[id("field")!]!
      checkFrame(field, field.bounds, field.accessibilityFrame())
      let link = host.views[id("inline")!]! as! SceneLinkTextView
      let (owner, rect) = link.inlineBox!
      checkFrame(owner, rect, link.accessibilityFrame())
      send(.leftMouseDown, point)
      send(.leftMouseUp, point)
      until("tap") { text("taps") == taps }
      precondition(text("local") == "1,10")
    }
    host.views[id("right")!]!.accessibilityPerformPress()
    until("right") { text("x") == "80" }
    // Inside the first 170 points of the presented card, outside the layout band.
    let edge = page.convert(layer.convert(CGPoint(x: 150, y: 135), to: page.layer), to: nil)
    send(.leftMouseDown, edge)
    send(.leftMouseDragged, CGPoint(x: edge.x + 20, y: edge.y))
    until("pan band") { text("x") == "100" }
    send(.leftMouseUp, CGPoint(x: edge.x + 20, y: edge.y))
    until("lift") { text("x") == "0" }
  }
}
