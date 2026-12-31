extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    startIfNeeded()
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong engine owner")
    }
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func field(_ key: Int) -> SceneTextField? {
      id("card-\(key)").flatMap { host.views[$0] } as? SceneTextField
    }
    func wait(_ message: @autoclosure () -> String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() || !macEditsSettled(host) {
        if Date() >= deadline { fatalError("\(message()) \(host.sessionError())") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    wait("first card") { field(0) != nil }
    let fitted = host.views[id("fitted")!] as! SceneScrollView
    let port = fitted.contentView
    let legacy = CommandLine.arguments.contains("Always")
    let hidden = host.views[id("hidden")!] as! SceneScrollView
    precondition(fitted.scrollerStyle == (legacy ? .legacy : .overlay))
    precondition(!hidden.hasHorizontalScroller)
    let document = fitted.documentView!
    document.postsFrameChangedNotifications = true
    let observer = NotificationCenter.default.addObserver(
      forName: NSView.frameDidChangeNotification, object: document, queue: nil
    ) { _ in
      MainActor.assumeIsolated {
        let width = document.frame.width
        precondition(width == 54_990 || width == 64_990, "intermediate width \(width)")
      }
    }
    defer { NotificationCenter.default.removeObserver(observer) }
    func checkWidths(_ pane: CGFloat) {
      for list in [fitted, hidden] {
        list.layoutSubtreeIfNeeded()
        let clip = list.contentView
        precondition(
          clip.bounds.width == pane && clip.documentRect.width == 500 * (pane + 10) / 3 - 10,
          "clip \(clip.bounds) document \(clip.documentRect)")
        precondition(legacy && list === fitted ? clip.bounds.height < 96 : clip.bounds.height == 96)
      }
    }
    wait("horizontal track in \(port.bounds), document \(document.frame)") {
      fitted.layoutSubtreeIfNeeded()
      return (!legacy || port.bounds.height < 96) && document.frame.height == port.bounds.height
    }
    checkWidths(320)
    let strip = host.views[id("shelf")!] as! SceneScrollView
    let clip = strip.contentView
    func check(
      _ key: Int, x: CGFloat, offset: CGFloat = 0, width: CGFloat = 100,
      gap: CGFloat = 14, count: Int = 2000
    ) {
      let extent = CGFloat(count) * (width + gap) - gap
      wait("card \(key) at \(x), got \(clip.bounds) in \(clip.documentRect)") {
        guard let view = field(key) else { return false }
        let frame = view.convert(view.bounds, to: clip)
        return clip.bounds.minX == x && frame.minX == x - offset && !view.visibleRect.isEmpty
          && clip.documentRect.width == extent && strip.frame.height == width * 1.3
      }
      let mounted = host.views.values.compactMap { $0 as? SceneTextField }.count
      precondition(mounted < 20, "\(mounted) fields at \(key)")
    }
    func scroll(_ x: CGFloat) {
      clip.scroll(to: CGPoint(x: x, y: 0))
      strip.reflectScrolledClipView(clip)
      host.flushMacScrollReports()
    }
    func press(_ name: String) {
      precondition(host.performAccessiblePress(id(name)!))
    }

    check(0, x: 0)
    scroll(114_017)
    check(1000, x: 114_017, offset: 17)
    scroll(clip.scrollRange.maxX)
    check(1999, x: clip.scrollRange.maxX, offset: 100 - clip.bounds.width)
    press("jump")
    check(1234, x: 1234 * 114)
    func checkFit(_ width: CGFloat, offset: CGFloat = 25) {
      let x = 200 * (width + 10)
      wait("fitted card at \(x), got \(port.bounds) in \(port.documentRect)") {
        guard let card = id("fit-200").flatMap({ host.views[$0] }) else { return false }
        return card.frame.width == width && card.convert(card.bounds, to: port).minX == x
          && port.bounds.minX == x + offset && port.documentRect.width == 500 * (width + 10) - 10
      }
    }
    port.scroll(to: CGPoint(x: 22_025, y: 0))
    fitted.reflectScrolledClipView(port)
    host.flushMacScrollReports()
    checkFit(100)
    press("wider")
    checkFit(120)
    checkWidths(380)
    check(1234, x: 1234 * 164, width: 150)
    port.scroll(to: CGPoint(x: 26_115, y: 0))
    fitted.reflectScrolledClipView(port)
    host.flushMacScrollReports()
    checkFit(120, offset: 115)
    press("space")
    checkFit(100, offset: 0)
    checkWidths(320)
    check(1234, x: 1234 * 170, width: 150, gap: 20)

    window.becomeKey()
    let focused = field(1234)!
    precondition(window.makeFirstResponder(focused))
    let editor = focused.currentEditor() as! NSTextView
    press("insert")
    check(1234, x: 1235 * 170, width: 150, gap: 20, count: 2001)
    precondition(field(1234) === focused && focused.currentEditor() === editor)
    precondition(window.firstResponder === editor)
  }
}
