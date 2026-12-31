let fixtureAppActive = true
let fixtureBoardName = "org.example.drawn.\(ProcessInfo.processInfo.processIdentifier)"

// Stands for the system's picker, which would offer the pictures to real services.
final class NSSharingServicePicker: AppKit.NSSharingServicePicker {
  let items: [Any]

  override init(items: [Any]) {
    self.items = items
    super.init(items: items)
  }

  override func show(relativeTo _: NSRect, of _: NSView, preferredEdge _: NSRectEdge) {}
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("no window") }
    window.colorSpace = .sRGB
    window.orderFront(nil)
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label)") }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    until("page") {
      let image = host.views.values.lazy.compactMap { $0 as? SceneImageView }.first
      return find("copy") != nil && image?.currentImage != nil
    }
    // Red, blue and opacity, at a point of a picture that is 40 points wide.
    func colour(_ pixels: NSBitmapImageRep, _ x: Int, _ y: Int) -> [CGFloat] {
      let scale = pixels.pixelsWide / 40
      let colour = pixels.colorAt(x: x * scale, y: y * scale)!.usingColorSpace(.sRGB)!
      return [colour.redComponent, colour.blueComponent, colour.alphaComponent].map { $0.rounded() }
    }
    func check(_ name: String, _ pixels: NSBitmapImageRep, _ wide: Int, _ high: Int) {
      let size = (pixels.pixelsWide, pixels.pixelsHigh)
      let shown = [colour(pixels, 20, 5), colour(pixels, 20, 30)]
      guard size == (wide, high), shown == [[0, 1, 1], [1, 0, 1]] else {
        fatalError("\(name): \(size), \(shown)")
      }
    }
    precondition(host.performAccessiblePress(find("send")!))
    until("picker") { host.sharing.picker != nil }
    let items = host.sharing.picker!.items.map { $0 as! NSPreviewRepresentingActivityItem }
    let pictures = items.map {
      ($0.item as! NSImage).representations.first as! NSBitmapImageRep
    }
    let scale = Int(window.backingScaleFactor)
    precondition(pictures.count == 3)
    check("box", pictures[0], 40 * scale, 40 * scale)
    check("scroller", pictures[1], 40 * scale, 40 * scale)
    check("report", pictures[2], 120, 240)
    // The checkbox is over what the page draws.
    let mark = (0..<60).contains { x in
      (120..<240).contains { y in pictures[2].colorAt(x: x, y: y)!.greenComponent < 0.7 }
    }
    precondition(mark, "no checkbox")
    host.sharing.sharingServicePicker(host.sharing.picker!, didChoose: nil)
    let copy = host.clipboardPNG(find("scroller")!).flatMap(NSBitmapImageRep.init(data:))
    check("copy", copy!, 40 * scale, 40 * scale)
    // The report is on no page.
    let place = FileManager.default.temporaryDirectory.appendingPathComponent("drawn.png")
    _ = try! host.captureSnapshotPNG(to: place)
    let page = NSBitmapImageRep(data: try! Data(contentsOf: place))!
    let paper = page.colorAt(x: 10 * scale, y: page.pixelsHigh - 10 * scale)!
    precondition(paper.redComponent > 0.9 && paper.greenComponent > 0.9, "\(paper)")
  }
}
