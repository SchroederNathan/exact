extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    NSApp.finishLaunching()
    let host = sessionView!
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func view(_ name: String) -> NSView? { id(name).flatMap { host.views[$0] } }
    func until(_ ready: () -> Bool, line: Int = #line) {
      let end = Date().addingTimeInterval(10)
      while !ready() {
        precondition(Date() < end, "visibility at line \(line)")
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until { view("settings") != nil }
    precondition(view("tip")?.isAccessibilityElement() == true)
    let front = view("settings")!
    let frame = front.convert(front.bounds, to: host)
    let neighbour = view("count")!.frame
    let point = host.convert(CGPoint(x: frame.midX, y: frame.midY), to: nil)
    func hit(_ name: String) {
      let button = view(name)!
      let target = host.contentHit(at: point)
      precondition(target === button || target?.isDescendant(of: button) == true, name)
      precondition(button.isAccessibilityElement())
      precondition(host.performAccessiblePress(id(name)!))
    }
    hit("settings")
    until { front.window == nil }
    precondition(view("count")!.frame == neighbour)
    precondition(view("settings")?.isAccessibilityElement() != true)
    precondition(view("settings")?.acceptsFirstResponder != true)
    hit("behind")
    until { view("count")?.accessibilityLabel() == "Count 1" }
    precondition(view("stays")!.isAccessibilityElement())
    precondition(host.performAccessiblePress(id("stays")!))
    until { view("settings")?.isAccessibilityElement() == true }
    until { view("tip")?.isAccessibilityElement() != true }
    let restored = view("settings")!
    precondition(restored.convert(restored.bounds, to: host) == frame)
  }
}
