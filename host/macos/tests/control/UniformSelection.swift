extension ExactMacAppDelegate {
  /// A selected item has the colours of its window, and a button in the menu bar is not on the page.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    NSApp.finishLaunching()
    guard let host = sessionView else { fatalError("no window") }
    let deadline = Date().addingTimeInterval(8)
    func turn() { _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05)) }
    while host.testIds.isEmpty, Date() < deadline { turn() }
    func pixel(_ x: Int, _ y: Int) -> [CGFloat] {
      host.layoutSubtreeIfNeeded()
      let image = host.bitmapImageRepForCachingDisplay(in: host.bounds)!
      host.drawMacPicture(host, host.bounds, image, allowDefer: false) { _ in }
      let scale = image.pixelsWide / Int(host.bounds.width)
      // The display's numbers, which `colorAt` labels calibrated RGB.
      let seen = image.colorAt(x: x * scale, y: y * scale)!
      return [seen.redComponent, seen.greenComponent, seen.blueComponent]
    }
    func shows(_ what: String, _ x: Int, _ y: Int, _ colour: NSColor) {
      var wanted: [CGFloat] = []
      NSAppearance(named: .aqua)!.performAsCurrentDrawingAppearance {
        let colour = colour.usingColorSpace(.sRGB)!
        wanted = [colour.redComponent, colour.greenComponent, colour.blueComponent]
      }
      func isShown() -> Bool { zip(pixel(x, y), wanted).allSatisfy { abs($0 - $1) < 0.08 } }
      while !isShown(), Date() < deadline { turn() }
      if !isShown() { fatalError("\(what): \(pixel(x, y)), not \(wanted)") }
    }
    for key in [true, false, true] {
      host.isWindowKey = key
      let ground =
        key
        ? NSColor.selectedContentBackgroundColor : .unemphasizedSelectedContentBackgroundColor
      shows("the ground, key \(key)", 80, 50, ground)
      shows(
        "the letter, key \(key)", 20, 50,
        key ? .alternateSelectedControlTextColor : .unemphasizedSelectedTextColor)
      shows("the corner of the page", 2, 2, .white)
    }
  }
}
