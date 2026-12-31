extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func view(_ name: String) -> NSView? {
      host.testIds.first { $0.value == name }.flatMap { host.views[$0.key] }
    }
    func wait(_ line: Int = #line, _ done: () -> Bool) {
      let limit = Date().addingTimeInterval(10)
      while !done() {
        if Date() >= limit { fatalError("not settled at line \(line): \(left())") }
        window.layoutIfNeeded()
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
    }
    func left() -> CGFloat {
      guard let name = view("name"), let sheet = view("sheet") else { return .nan }
      return name.convert(name.bounds, to: nil).minX - sheet.convert(sheet.bounds, to: nil).minX
    }
    func press(_ name: String) {
      guard let id = host.testIds.first(where: { $0.value == name })?.key,
        host.performAccessiblePress(id)
      else { fatalError("\(name) was refused") }
    }
    /// The background window forwards no click, so this asks it which view would take one.
    func hit(_ x: CGFloat) -> Bool {
      let at = view("sheet")!.convert(NSPoint(x: x, y: 20), to: window.contentView!.superview)
      guard let found = window.contentView!.hitTest(at), let name = view("name") else {
        return false
      }
      return found === name || found.isDescendant(of: name)
    }
    wait { left() == 0 }
    let clip = (view("sheet") as! SceneScrollView).contentView
    clip.scroll(to: CGPoint(x: 150, y: 0))
    wait { left() == 0 }
    if !hit(40) || hit(120) { fatalError("a click misses the pinned column") }
    let picture = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
    host.drawMacPicture(host, host.bounds, picture, allowDefer: false) { _ in }
    let sheet = view("sheet")!
    let corner = sheet.convert(NSPoint(x: 5, y: 5), to: host)
    let scale = CGFloat(picture.pixelsWide) / host.bounds.width
    let ink = picture.colorAt(x: Int(corner.x * scale), y: Int(corner.y * scale))!
    if ink.redComponent < 0.8 || ink.greenComponent > 0.4 { fatalError("picture has \(ink)") }
    // A new place in the row, then a translation of its own that equals the scroll offset.
    press("wider")
    wait { left() == 20 }
    let textId = host.testIds.first { $0.value == "x" }!.key
    press("follow")
    wait { host.snapshot?.text(textId) == "Follows" && left() == 20 }
    clip.scroll(to: CGPoint(x: 100, y: 0))
    wait { left() == 20 }
    press("free")
    wait { left() == -80 }
  }
}
